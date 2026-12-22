using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Clip extrapolation in <see cref="TimelineSampler"/>: how each <see cref="CurveExtrapolation"/>
/// mode maps a time outside a curve clip's range to local time, normalized time and weight, and
/// which clip fills a gap between clip ranges on a track.
/// </summary>
public class TimelineExtrapolationTests
{
    private const float Tol = 1e-4f;

    private static TrackTypeId BoundId => new(99);

    private static Curve<float> Ramp =>
        new(new[] { new CurveKey<float>(0f, 0f), new CurveKey<float>(1f, 1f) }, CurveInterpolation.Linear);

    // ---------------------------------------------------------------------
    // Mapping per mode
    // ---------------------------------------------------------------------

    /// <summary>
    /// The clip runs from 7 to 9 at speed 1.5, so its local length is L = 3 and in range
    /// u = (t - 7) * 1.5. Rows sample about three periods before the clip, just before it, its
    /// start, just before its end, its end, just after it, and about three periods after it.
    /// The curve wrap keeps the end of the keyed range, so a looping clip reads u = L at its end
    /// and starts the next pass just after it.
    /// </summary>
    [Theory]
    [InlineData(null, 1.2f, -8.7f, 0f, 0f)]
    [InlineData(null, 6.99f, -0.015f, 0f, 0f)]
    [InlineData(null, 7f, 0f, 0f, 1f)]
    [InlineData(null, 8.99f, 2.985f, 0.995f, 1f)]
    [InlineData(null, 9f, 3f, 1f, 0f)]
    [InlineData(null, 9.01f, 3.015f, 1f, 0f)]
    [InlineData(null, 13.5f, 9.75f, 1f, 0f)]
    [InlineData(CurveExtrapolation.Clamp, 1.2f, 0f, 0f, 1f)]
    [InlineData(CurveExtrapolation.Clamp, 6.99f, 0f, 0f, 1f)]
    [InlineData(CurveExtrapolation.Clamp, 7f, 0f, 0f, 1f)]
    [InlineData(CurveExtrapolation.Clamp, 8.99f, 2.985f, 0.995f, 1f)]
    [InlineData(CurveExtrapolation.Clamp, 9f, 3f, 1f, 1f)]
    [InlineData(CurveExtrapolation.Clamp, 9.01f, 3f, 1f, 1f)]
    [InlineData(CurveExtrapolation.Clamp, 13.5f, 3f, 1f, 1f)]
    [InlineData(CurveExtrapolation.Loop, 1.2f, 0.3f, 0.1f, 1f)]
    [InlineData(CurveExtrapolation.Loop, 6.99f, 2.985f, 0.995f, 1f)]
    [InlineData(CurveExtrapolation.Loop, 7f, 0f, 0f, 1f)]
    [InlineData(CurveExtrapolation.Loop, 8.99f, 2.985f, 0.995f, 1f)]
    [InlineData(CurveExtrapolation.Loop, 9f, 3f, 1f, 1f)]
    [InlineData(CurveExtrapolation.Loop, 9.01f, 0.015f, 0.005f, 1f)]
    [InlineData(CurveExtrapolation.Loop, 13.5f, 0.75f, 0.25f, 1f)]
    [InlineData(CurveExtrapolation.PingPong, 1.2f, 2.7f, 0.9f, 1f)]
    [InlineData(CurveExtrapolation.PingPong, 6.99f, 0.015f, 0.005f, 1f)]
    [InlineData(CurveExtrapolation.PingPong, 7f, 0f, 0f, 1f)]
    [InlineData(CurveExtrapolation.PingPong, 8.99f, 2.985f, 0.995f, 1f)]
    [InlineData(CurveExtrapolation.PingPong, 9f, 3f, 1f, 1f)]
    [InlineData(CurveExtrapolation.PingPong, 9.01f, 2.985f, 0.995f, 1f)]
    [InlineData(CurveExtrapolation.PingPong, 13.5f, 2.25f, 0.75f, 1f)]
    public void Mode_MapsTimeAroundTheClip(
        CurveExtrapolation? mode,
        float time,
        float local,
        float normalized,
        float weight
    )
    {
        var clip = CurveClip("move", 7f, 2f, Ramp);
        clip.SpeedMultiplier = 1.5f;
        clip.PreExtrapolation = mode;
        clip.PostExtrapolation = mode;

        Assert.Equal(local, TimelineSampler.ClipLocalTime(clip, time), Tol);
        Assert.Equal(normalized, TimelineSampler.ClipNormalizedTime(clip, time), Tol);
        Assert.Equal(weight, TimelineSampler.ClipBlendWeight(clip, time), Tol);
    }

    [Fact]
    public void PreAndPostModes_ApplyOnlyOnTheirOwnSide()
    {
        var clip = CurveClip("move", 7f, 2f, Ramp);
        clip.SpeedMultiplier = 1.5f;
        clip.PreExtrapolation = CurveExtrapolation.PingPong;

        Assert.Equal(2.7f, TimelineSampler.ClipLocalTime(clip, 1.2f), Tol);
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(clip, 1.2f));
        Assert.Equal(9.75f, TimelineSampler.ClipLocalTime(clip, 13.5f), Tol);
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 13.5f));
    }

    [Fact]
    public void BlendRamps_ApplyOnlyInsideTheRange()
    {
        // The blend-in lifts the weight inside the clip; after it, the held value has full
        // weight. Nothing is extrapolated before the clip.
        var clip = CurveClip("move", 2f, 2f, Ramp);
        clip.BlendInCurve = Ease.Linear;
        clip.BlendInDuration = 1f;
        clip.PostExtrapolation = CurveExtrapolation.Clamp;

        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 1.5f));
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 2f), Tol);
        Assert.Equal(0.5f, TimelineSampler.ClipBlendWeight(clip, 2.5f), Tol);
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(clip, 3.5f), Tol);
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(clip, 4f));
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(clip, 100f));
    }

    /// <summary>
    /// Extrapolation authored where it cannot be sampled is a validation error (see
    /// <see cref="TimelineValidatorTests"/>); at runtime the clip behaves as if it had none.
    /// </summary>
    [Theory]
    [InlineData("activation", 1f)]
    [InlineData("override", 1f)]
    [InlineData("curve", 0f)]
    [InlineData("curve", -1f)]
    public void ClipThatCannotExtrapolate_IsNotExtrapolated(string kind, float speed)
    {
        TimelineClip clip = kind switch
        {
            "activation" => ActivationClip("c", 1f, 1f),
            "override" => AnimationOverrideClip("c", 1f, 1f, Ramp, "Speed"),
            _ => CurveClip("c", 1f, 1f, Ramp),
        };
        clip.SpeedMultiplier = speed;
        clip.PreExtrapolation = CurveExtrapolation.Clamp;
        clip.PostExtrapolation = CurveExtrapolation.Loop;
        var track = Track("Lane", BoundId);
        track.AddClip(clip);

        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 0.5f));
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 3f));
        Assert.Equal(2f * speed, TimelineSampler.ClipLocalTime(clip, 3f), Tol);
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 0.5f));
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 3f));
    }

    /// <summary>
    /// A clip maps its time only, so the curve modes that change values are a validation error
    /// (see <see cref="TimelineValidatorTests"/>) and leave the clip unextrapolated at runtime.
    /// </summary>
    [Theory]
    [InlineData(CurveExtrapolation.LoopWithOffset)]
    [InlineData(CurveExtrapolation.Linear)]
    public void ValueOnlyMode_IsNotExtrapolated(CurveExtrapolation mode)
    {
        var clip = CurveClip("c", 1f, 1f, Ramp);
        clip.PreExtrapolation = mode;
        clip.PostExtrapolation = mode;
        var track = Track("Lane", BoundId);
        track.AddClip(clip);

        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 0.5f));
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 3f));
        Assert.Equal(-0.5f, TimelineSampler.ClipLocalTime(clip, 0.5f), Tol);
        Assert.Equal(2f, TimelineSampler.ClipLocalTime(clip, 3f), Tol);
        Assert.Equal(1f, TimelineSampler.ClipNormalizedTime(clip, 3f), Tol);
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 0.5f));
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 3f));
    }

    // ---------------------------------------------------------------------
    // Gap ownership
    // ---------------------------------------------------------------------

    [Fact]
    public void Gap_AfterAClipWithPost_BelongsToThatClip()
    {
        var (track, a, _) = TwoClips(CurveExtrapolation.Clamp, null);

        Assert.Same(a, TimelineSampler.FindExtrapolatingClip(track, 2f));
        Assert.Same(a, TimelineSampler.FindExtrapolatingClip(track, 3f));
        Assert.Same(a, TimelineSampler.FindExtrapolatingClip(track, 3.99f));
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 1.5f));
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 4f));
    }

    [Fact]
    public void Gap_WithoutPost_IsFilledByTheNextClipsPre()
    {
        var (track, _, b) = TwoClips(null, CurveExtrapolation.Clamp);

        Assert.Same(b, TimelineSampler.FindExtrapolatingClip(track, 2f));
        Assert.Same(b, TimelineSampler.FindExtrapolatingClip(track, 3f));
    }

    [Fact]
    public void Gap_ClaimedByBothNeighbors_IsAValidationError_AndPlaybackUsesThePost()
    {
        var (track, a, _) = TwoClips(CurveExtrapolation.Clamp, CurveExtrapolation.Loop);

        Assert.Same(a, TimelineSampler.FindExtrapolatingClip(track, 3f));

        var error = Assert.Single(TimelineValidator.Validate(Asset(10f, new[] { track })), d =>
            d.Code == "ExtrapolationGapConflict"
        );
        Assert.Equal(TimelineDiagnosticSeverity.Error, error.Severity);
        Assert.Equal(track.Id, error.TrackId);
        Assert.Contains("track 'Lane'", error.Message);
        Assert.Contains("'a' (post-extrapolation) and 'b' (pre-extrapolation)", error.Message);
        Assert.Contains("t=2", error.Message);
    }

    [Fact]
    public void Gap_ClaimedByTwoClipsEndingTogether_IsAValidationError()
    {
        var a = CurveClip("a", 0f, 2f, Ramp);
        var b = CurveClip("b", 1f, 1f, Ramp);
        a.PostExtrapolation = CurveExtrapolation.Clamp;
        b.PostExtrapolation = CurveExtrapolation.Loop;
        var track = Track("Lane", BoundId);
        track.AddClip(a);
        track.AddClip(b);

        Assert.Same(a, TimelineSampler.FindExtrapolatingClip(track, 3f));

        var error = Assert.Single(TimelineValidator.Validate(Asset(10f, new[] { track })), d =>
            d.Code == "ExtrapolationGapConflict"
        );
        Assert.Contains("'a' (post-extrapolation) and 'b' (post-extrapolation)", error.Message);
    }

    [Fact]
    public void FirstClipsPre_ReachesBackToTimeZero()
    {
        var (track, a, _) = TwoClips(null, null);
        a.PreExtrapolation = CurveExtrapolation.Loop;

        Assert.Same(a, TimelineSampler.FindExtrapolatingClip(track, 0f));
        Assert.Same(a, TimelineSampler.FindExtrapolatingClip(track, 0.5f));
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, -0.5f));
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, float.NaN));
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 3f));
    }

    [Fact]
    public void LastClipsPost_HasNoEnd()
    {
        var (track, _, b) = TwoClips(null, null);
        b.PostExtrapolation = CurveExtrapolation.PingPong;

        Assert.Same(b, TimelineSampler.FindExtrapolatingClip(track, 5f));
        Assert.Same(b, TimelineSampler.FindExtrapolatingClip(track, 1000f));
    }

    [Fact]
    public void Post_StopsAtTheNextClip()
    {
        // 'a' fills the gap up to 'b'; after 'b' only 'b' could fill, and it does not.
        var (track, _, _) = TwoClips(CurveExtrapolation.Clamp, null);

        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 5f));
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 1000f));
    }

    [Fact]
    public void NestedClipsPost_DoesNotReachPastTheClipAroundIt()
    {
        var inner = CurveClip("inner", 1f, 1f, Ramp);
        inner.PostExtrapolation = CurveExtrapolation.Clamp;
        var track = Track("Lane", BoundId);
        track.AddClip(CurveClip("outer", 0f, 4f, Ramp));
        track.AddClip(inner);

        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 3f));
        Assert.Null(TimelineSampler.FindExtrapolatingClip(track, 5f));
    }

    [Fact]
    public void ZeroDurationClip_DoesNotSplitAGap()
    {
        var (track, a, _) = TwoClips(CurveExtrapolation.Clamp, null);
        track.AddClip(CurveClip("instant", 3f, 0f, Ramp));

        Assert.Same(a, TimelineSampler.FindExtrapolatingClip(track, 3.5f));
    }

    /// <summary>Clip 'a' on [1, 2) and clip 'b' on [4, 5) on track 'Lane'.</summary>
    private static (TimelineTrack Track, TimelineClip A, TimelineClip B) TwoClips(
        CurveExtrapolation? aPost,
        CurveExtrapolation? bPre
    )
    {
        var a = CurveClip("a", 1f, 1f, Ramp);
        a.PostExtrapolation = aPost;
        var b = CurveClip("b", 4f, 1f, Ramp);
        b.PreExtrapolation = bPre;
        var track = Track("Lane", BoundId);
        track.AddClip(a);
        track.AddClip(b);
        return (track, a, b);
    }
}
