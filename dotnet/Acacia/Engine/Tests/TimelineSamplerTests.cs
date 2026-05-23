using System.Numerics;
using Acacia.Engine.Timeline;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Sampler math + the formally verifiable properties enumerated in spec section 14:
/// linear-clip sampling correctness, seek correctness (statelessness), and blend weight
/// normalization. Stateful properties (signal fire timing, fired-set behavior) belong on the
/// TimelinePlayer test suite and land alongside that class.
/// </summary>
public class TimelineSamplerTests
{
    private const float Tol = 1e-5f;

    // ---------------------------------------------------------------------
    // Local / normalized time
    // ---------------------------------------------------------------------

    [Fact]
    public void ClipLocalTime_AppliesStartOffsetAndSpeedMultiplier()
    {
        var clip = new TimelineClip(startTime: 1f, duration: 2f) { SpeedMultiplier = 2f };
        Assert.Equal(0f, TimelineSampler.ClipLocalTime(clip, 1f), Tol);
        Assert.Equal(2f, TimelineSampler.ClipLocalTime(clip, 2f), Tol);
        Assert.Equal(4f, TimelineSampler.ClipLocalTime(clip, 3f), Tol);
    }

    [Fact]
    public void ClipNormalizedTime_ClampsAndScales()
    {
        var clip = new TimelineClip(startTime: 1f, duration: 4f);
        Assert.Equal(0f, TimelineSampler.ClipNormalizedTime(clip, -10f), Tol);
        Assert.Equal(0f, TimelineSampler.ClipNormalizedTime(clip, 1f), Tol);
        Assert.Equal(0.5f, TimelineSampler.ClipNormalizedTime(clip, 3f), Tol);
        Assert.Equal(1f, TimelineSampler.ClipNormalizedTime(clip, 5f), Tol);
        Assert.Equal(1f, TimelineSampler.ClipNormalizedTime(clip, 99f), Tol);
    }

    [Fact]
    public void ClipLocalTime_AndNormalizedTime_ReturnZeroForInstantClips()
    {
        var instant = new TimelineClip(2f, 0f);
        Assert.Equal(0f, TimelineSampler.ClipLocalTime(instant, 2f));
        Assert.Equal(0f, TimelineSampler.ClipNormalizedTime(instant, 2f));
    }

    // ---------------------------------------------------------------------
    // Blend weight ramps
    // ---------------------------------------------------------------------

    [Fact]
    public void ClipBlendWeight_NoRamps_IsOneInsideAndZeroOutside()
    {
        var clip = new TimelineClip(0f, 2f);
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, -0.5f));
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(clip, 0f));
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(clip, 1f));
        // End boundary is exclusive: [start, start + duration).
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 2f));
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 2.5f));
    }

    [Fact]
    public void ClipBlendWeight_LinearInRamp_LiftsFromZeroToOne()
    {
        var clip = new TimelineClip(0f, 4f)
        {
            BlendInCurve = Ease.Linear,
            BlendInDuration = 1f,
        };
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 0f), Tol);
        Assert.Equal(0.25f, TimelineSampler.ClipBlendWeight(clip, 0.25f), Tol);
        Assert.Equal(0.5f, TimelineSampler.ClipBlendWeight(clip, 0.5f), Tol);
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(clip, 1f), Tol);
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(clip, 2f), Tol);
    }

    [Fact]
    public void ClipBlendWeight_LinearOutRamp_FallsFromOneToZero()
    {
        var clip = new TimelineClip(0f, 4f)
        {
            BlendOutCurve = Ease.Linear,
            BlendOutDuration = 1f,
        };
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(clip, 2.5f), Tol);
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(clip, 3f), Tol);
        Assert.Equal(0.5f, TimelineSampler.ClipBlendWeight(clip, 3.5f), Tol);
        Assert.Equal(0.25f, TimelineSampler.ClipBlendWeight(clip, 3.75f), Tol);
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(clip, 4f), Tol);
    }

    [Fact]
    public void ClipBlendWeight_InstantClip_PeaksOnlyAtStart()
    {
        var instant = new TimelineClip(2f, 0f);
        Assert.Equal(1f, TimelineSampler.ClipBlendWeight(instant, 2f));
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(instant, 1.9f));
        Assert.Equal(0f, TimelineSampler.ClipBlendWeight(instant, 2.1f));
    }

    // ---------------------------------------------------------------------
    // Active clip lookup
    // ---------------------------------------------------------------------

    [Fact]
    public void FindActiveClips_SingleNonOverlappingClip_ReturnsItAsPrimary()
    {
        var track = new TimelineTrack("Pos", new TrackTypeId(1), ".");
        var clip = new TimelineClip(1f, 2f);
        track.AddClip(clip);

        var active = TimelineSampler.FindActiveClips(track, 2f);
        Assert.Same(clip, active.Primary);
        Assert.Null(active.Secondary);
    }

    [Fact]
    public void FindActiveClips_OutsideAllClips_ReturnsBothNull()
    {
        var track = new TimelineTrack("Pos", new TrackTypeId(1), ".");
        track.AddClip(new TimelineClip(0f, 1f));
        track.AddClip(new TimelineClip(2f, 1f));

        var active = TimelineSampler.FindActiveClips(track, 1.5f);
        Assert.Null(active.Primary);
        Assert.Null(active.Secondary);
    }

    [Fact]
    public void FindActiveClips_TwoOverlappingClips_FillsPrimaryAndSecondaryByStartTime()
    {
        var track = new TimelineTrack("Pos", new TrackTypeId(1), ".");
        var clipA = new TimelineClip(0f, 3f);
        var clipB = new TimelineClip(2f, 3f);
        track.AddClip(clipA);
        track.AddClip(clipB);

        var active = TimelineSampler.FindActiveClips(track, 2.5f);
        Assert.Same(clipA, active.Primary);
        Assert.Same(clipB, active.Secondary);
    }

    [Fact]
    public void FindActiveClips_ThreeWayOverlap_TakesFirstTwoToProtectPlayback()
    {
        // Build-time validator rejects this configuration; this test pins runtime
        // graceful behavior so a misconfigured asset cannot crash playback.
        var track = new TimelineTrack("Pos", new TrackTypeId(1), ".");
        var a = new TimelineClip(0f, 5f);
        var b = new TimelineClip(1f, 5f);
        var c = new TimelineClip(2f, 5f);
        track.AddClip(a); track.AddClip(b); track.AddClip(c);

        var active = TimelineSampler.FindActiveClips(track, 3f);
        Assert.Same(a, active.Primary);
        Assert.Same(b, active.Secondary);
    }

    // ---------------------------------------------------------------------
    // Crossfade blends -- spec section 5.2 verifiable properties
    // ---------------------------------------------------------------------

    [Fact]
    public void BlendFloat_WeightedAverage_MatchesExpectedFormula()
    {
        Assert.Equal(1f, TimelineSampler.Blend(1f, 5f, 1f, 0f), Tol);
        Assert.Equal(5f, TimelineSampler.Blend(1f, 5f, 0f, 1f), Tol);
        Assert.Equal(3f, TimelineSampler.Blend(1f, 5f, 1f, 1f), Tol);
        Assert.Equal(2f, TimelineSampler.Blend(1f, 5f, 3f, 1f), Tol);
    }

    [Fact]
    public void BlendFloat_BothWeightsZero_HoldsPrimary()
    {
        Assert.Equal(7f, TimelineSampler.Blend(7f, 99f, 0f, 0f));
    }

    [Fact]
    public void BlendVec3_LerpsPerAxisByNormalizedSecondaryWeight()
    {
        var a = new Vector3(0f, 0f, 0f);
        var b = new Vector3(2f, 4f, 6f);
        var blended = TimelineSampler.Blend(a, b, 1f, 1f);
        Assert.Equal(1f, blended.X, Tol);
        Assert.Equal(2f, blended.Y, Tol);
        Assert.Equal(3f, blended.Z, Tol);
    }

    [Fact]
    public void BlendQuat_TakesShortestArc()
    {
        var a = Quaternion.Identity;
        var b = Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 2f);
        var blended = TimelineSampler.Blend(a, b, 1f, 1f);
        var expected = Quaternion.Slerp(a, b, 0.5f);
        // Shortest-arc agreement: absolute dot near 1.
        Assert.True(MathF.Abs(Quaternion.Dot(blended, expected)) > 0.999f);
    }

    // ---------------------------------------------------------------------
    // Spec section 14 -- formally verifiable property: seek correctness
    // ---------------------------------------------------------------------
    //
    // Statelessness means asking the sampler the same question twice at the same time
    // always produces identical output, regardless of any "history" in between. This is
    // the foundational property that lets seek, scrub, and network sync be trivial.

    [Fact]
    public void Sampler_IsStateless_RepeatedQueriesProduceIdenticalOutput()
    {
        var clip = new TimelineClip(0f, 2f) { BlendInDuration = 0.5f };

        for (int trial = 0; trial < 4; trial++)
        {
            // Pretend an arbitrary "history" of queries happened: weights at random times.
            TimelineSampler.ClipBlendWeight(clip, 1.7f);
            TimelineSampler.ClipBlendWeight(clip, 0.0f);
            TimelineSampler.ClipBlendWeight(clip, 1.99f);
        }

        // Now ask the canonical question and confirm it always produces the same answer.
        float a = TimelineSampler.ClipBlendWeight(clip, 0.25f);
        float b = TimelineSampler.ClipBlendWeight(clip, 0.25f);
        float c = TimelineSampler.ClipBlendWeight(clip, 0.25f);
        Assert.Equal(0.5f, a, Tol);
        Assert.Equal(a, b);
        Assert.Equal(b, c);
    }

    // ---------------------------------------------------------------------
    // Spec section 14 -- linear clip sampling correctness (via AnimationCurve)
    // ---------------------------------------------------------------------
    //
    // Sampler integrates with the curve type from commit 1. This test stitches the two
    // together: at t=start returns v0, t=end returns v1, t=midpoint returns the midpoint.

    [Fact]
    public void LinearCurveSampledAtClipBoundaries_MatchesExpectedKeyframeValues()
    {
        var clip = new TimelineClip(startTime: 1f, duration: 4f);
        var curve = new AnimationCurve<float>(
            new[]
            {
                new Keyframe<float>(0f, 10f),
                new Keyframe<float>(4f, 30f),
            },
            InterpolationMode.Linear);

        // Sample at clip start: local time 0, curve value at 0 == 10.
        float v0 = curve.Sample(TimelineSampler.ClipLocalTime(clip, 1f));
        Assert.Equal(10f, v0, Tol);

        // Sample at midpoint: local time 2, curve value at 2 == 20.
        float vMid = curve.Sample(TimelineSampler.ClipLocalTime(clip, 3f));
        Assert.Equal(20f, vMid, Tol);

        // Sample at the clip's end-exclusive boundary: local time 4, curve value at 4 == 30.
        float vEnd = curve.Sample(TimelineSampler.ClipLocalTime(clip, 5f));
        Assert.Equal(30f, vEnd, Tol);
    }
}
