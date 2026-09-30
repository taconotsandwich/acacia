using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Behavioral parity tests for <see cref="AnimationCurve{T}"/>, transcribed from
/// <c>crates/acacia-animation3d/src/curve.rs</c>'s <c>#[cfg(test)] mod tests</c>.
/// The Rust and C# implementations must agree on every observable behavior; new tests
/// should be added in both places.
/// </summary>
public class AnimationCurveTests
{
    private const float Tol = 1e-6f;

    private static Keyframe<T> Kf<T>(float time, T value) => new(time, value);

    // ---------------------------------------------------------------------
    // FindSegment
    // ---------------------------------------------------------------------

    [Fact]
    public void FindSegment_BasicSamplePoints_HitExpectedSegments()
    {
        var curve = new AnimationCurve<float>(
            new[] { Kf(0f, 0f), Kf(1f, 1f), Kf(2f, 2f) },
            InterpolationMode.Linear);

        var (idx, alpha) = curve.FindSegment(0f);
        Assert.Equal(0, idx);
        Assert.Equal(0f, alpha, Tol);

        (idx, alpha) = curve.FindSegment(0.5f);
        Assert.Equal(0, idx);
        Assert.Equal(0.5f, alpha, Tol);

        (idx, alpha) = curve.FindSegment(1f);
        Assert.Equal(0, idx);
        Assert.Equal(1f, alpha, Tol);

        (idx, alpha) = curve.FindSegment(1.5f);
        Assert.Equal(1, idx);
        Assert.Equal(0.5f, alpha, Tol);

        (idx, alpha) = curve.FindSegment(2f);
        Assert.Equal(1, idx);
        Assert.Equal(1f, alpha, Tol);
    }

    [Fact]
    public void FindSegment_OutOfRangeTimes_ClampToFirstAndLastSegments()
    {
        var curve = new AnimationCurve<float>(
            new[] { Kf(1f, 0f), Kf(2f, 1f), Kf(3f, 2f) },
            InterpolationMode.Linear);

        var (idx, alpha) = curve.FindSegment(0f);
        Assert.Equal(0, idx);
        Assert.Equal(0f, alpha, Tol);

        (idx, alpha) = curve.FindSegment(99f);
        Assert.Equal(1, idx);
        Assert.Equal(1f, alpha, Tol);
    }

    [Fact]
    public void Constructor_UnorderedKeyframes_AreSortedByTotalTimeOrder()
    {
        var curve = new AnimationCurve<float>(
            new[] { Kf(2f, 2f), Kf(0f, 0f), Kf(1f, 1f) },
            InterpolationMode.Linear);

        Assert.Equal(0f, curve.Keyframes[0].Time, Tol);
        Assert.Equal(1f, curve.Keyframes[1].Time, Tol);
        Assert.Equal(2f, curve.Keyframes[2].Time, Tol);
        Assert.Equal(0.5f, curve.Sample(0.5f), Tol);
    }

    // ---------------------------------------------------------------------
    // NaN safety (IEEE 754 total order)
    // ---------------------------------------------------------------------

    [Fact]
    public void PositiveNaNTime_InKeyframeAndQuery_SortsToEndAndClamps()
    {
        // Use the explicit positive-NaN bit pattern. .NET's `float.NaN` constant has the
        // *negative* NaN bit pattern (0xFFC00000), which under IEEE 754 total order sorts
        // before every finite value -- the opposite end from Rust's `f32::NAN` (0x7FC00000).
        // The Rust reference test uses positive NaN, so we do the same to preserve parity.
        float positiveNaN = BitConverter.Int32BitsToSingle(0x7FC0_0000);

        var curve = new AnimationCurve<float>(
            new[] { Kf(0f, 0f), Kf(1f, 1f), Kf(positiveNaN, 10f) },
            InterpolationMode.Linear);

        var (idx, alpha) = curve.FindSegment(positiveNaN);
        Assert.Equal(1, idx);
        Assert.Equal(1f, alpha, Tol);

        // Mid-segment sample of the valid range still works.
        Assert.Equal(0.5f, curve.Sample(0.5f), Tol);
    }

    [Fact]
    public void NegativeNaNTime_UsesTotalOrderWithoutThrowing()
    {
        // Bit pattern for a negative NaN. Total order puts negative NaN before any non-NaN.
        float negativeNaN = BitConverter.Int32BitsToSingle(unchecked((int)0xffc0_0000));

        var curve = new AnimationCurve<float>(
            new[] { Kf(1f, 1f), Kf(negativeNaN, -1f), Kf(0f, 0f) },
            InterpolationMode.Linear);

        Assert.True(float.IsNaN(curve.Keyframes[0].Time));
        // Sampling in the valid (non-NaN) range still produces the expected lerp.
        Assert.Equal(0.5f, curve.Sample(0.5f), Tol);
    }

    // ---------------------------------------------------------------------
    // Sample: float
    // ---------------------------------------------------------------------

    [Fact]
    public void SampleFloat_LinearMidpoint_ReturnsLerpedValue()
    {
        var curve = new AnimationCurve<float>(
            new[] { Kf(0f, 1f), Kf(1f, 2f) },
            InterpolationMode.Linear);

        Assert.Equal(1.5f, curve.Sample(0.5f), Tol);
    }

    [Fact]
    public void SampleFloat_LinearAtEndpoints_ReturnsKeyframeValuesExactly()
    {
        var curve = new AnimationCurve<float>(
            new[] { Kf(0f, 1f), Kf(1f, 5f) },
            InterpolationMode.Linear);

        Assert.Equal(1f, curve.Sample(0f), Tol);
        Assert.Equal(5f, curve.Sample(1f), Tol);
    }

    // ---------------------------------------------------------------------
    // Sample: Vector3
    // ---------------------------------------------------------------------

    [Fact]
    public void SampleVec3_LinearMidpoint_ReturnsLerpedVector()
    {
        var curve = new AnimationCurve<Vector3>(
            new[]
            {
                Kf(0f, Vector3.Zero),
                Kf(1f, new Vector3(2f, 4f, 6f)),
            },
            InterpolationMode.Linear);

        var v = curve.Sample(0.5f);
        Assert.Equal(1f, v.X, Tol);
        Assert.Equal(2f, v.Y, Tol);
        Assert.Equal(3f, v.Z, Tol);
    }

    // ---------------------------------------------------------------------
    // Sample: Quaternion
    // ---------------------------------------------------------------------

    [Fact]
    public void SampleQuat_DotNegativePair_UsesShortestArc()
    {
        // Two quaternions representing rotations whose dot product is negative
        // (same final rotation reached via the long arc if interpolated naively).
        Quaternion a = Quaternion.Identity;
        Quaternion bPositive = Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 2f);
        Quaternion b = -bPositive; // forces dot(a, b) < 0

        Assert.True(Quaternion.Dot(a, b) < 0f);

        var curve = new AnimationCurve<Quaternion>(
            new[] { Kf(0f, a), Kf(1f, b) },
            InterpolationMode.Linear);

        var mid = curve.Sample(0.5f);
        // Shortest-arc slerp should match interpolating toward the equivalent positive quat.
        var expected = Quaternion.Slerp(a, bPositive, 0.5f);
        float dot = MathF.Abs(Quaternion.Dot(mid, expected));
        Assert.True(dot > 0.999f, $"shortest-arc slerp mismatch, dot={dot}");
    }

    // ---------------------------------------------------------------------
    // Step: each key holds from its own time until the next key (glTF STEP)
    // ---------------------------------------------------------------------

    /// <summary>
    /// Sample times against stepped keys at 0, 1 and 2 s, each with the index of the key held
    /// there: the first key holds before the curve and the last one after it.
    /// </summary>
    public static TheoryData<float, int> StepTimes => new()
    {
        { -1f, 0 },
        { 0f, 0 },
        { 0.5f, 0 },
        { MathF.BitDecrement(1f), 0 },
        { 1f, 1 },
        { 1.5f, 1 },
        { MathF.BitDecrement(2f), 1 },
        { 2f, 2 },
        { 99f, 2 },
    };

    [Theory]
    [MemberData(nameof(StepTimes))]
    public void Sample_Step_EveryValueType_HoldsEachKeyFromItsOwnTime(float time, int held)
    {
        AssertStepHolds(time, held, static (c, t) => c.Sample(t), 10f, 20f, 30f);
        AssertStepHolds(time, held, static (c, t) => c.Sample(t), Vector2.UnitX, Vector2.UnitY, Vector2.One);
        AssertStepHolds(time, held, static (c, t) => c.Sample(t), Vector3.UnitX, Vector3.UnitY, Vector3.UnitZ);
        AssertStepHolds(time, held, static (c, t) => c.Sample(t), Vector4.UnitX, Vector4.UnitY, Vector4.UnitZ);
        AssertStepHolds(
            time,
            held,
            static (c, t) => c.Sample(t),
            Quaternion.Identity,
            Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 2f),
            Quaternion.CreateFromAxisAngle(Vector3.UnitX, MathF.PI / 2f));
        AssertStepHolds(time, held, static (c, t) => c.Sample(t), Color.Red, Color.Green, Color.Blue);
    }

    [Theory]
    [MemberData(nameof(StepTimes))]
    public void SampleStep_NonInterpolableValue_HoldsEachKeyFromItsOwnTime(float time, int held)
    {
        AssertStepHolds(time, held, static (c, t) => c.SampleStep(t), Lamp.Off, Lamp.On, Lamp.Blinking);
    }

    [Fact]
    public void SampleStep_NaNTimes_FollowTotalOrder()
    {
        float positiveNaN = BitConverter.Int32BitsToSingle(0x7FC0_0000);
        float negativeNaN = BitConverter.Int32BitsToSingle(unchecked((int)0xFFC0_0000));
        var curve = new AnimationCurve<int>(
            new[] { Kf(0f, 0), Kf(1f, 1), Kf(positiveNaN, 2) },
            InterpolationMode.Step);

        // Positive NaN sorts after every number and negative NaN before every key.
        Assert.Equal(1, curve.SampleStep(99f));
        Assert.Equal(2, curve.SampleStep(positiveNaN));
        Assert.Equal(0, curve.SampleStep(negativeNaN));
    }

    [Fact]
    public void SampleStep_EmptyOrSingleKeyCurve_ReturnsDefaultOrThatValue()
    {
        var empty = new AnimationCurve<string>(Array.Empty<Keyframe<string>>(), InterpolationMode.Step);
        Assert.Null(empty.SampleStep(0f));

        var single = new AnimationCurve<string>(new[] { Kf(1f, "on") }, InterpolationMode.Step);
        Assert.Equal("on", single.SampleStep(0f));
        Assert.Equal("on", single.SampleStep(5f));
    }

    [Fact]
    public void StepCurveClip_PlayedByTimelinePlayer_AppliesTheLastKeyAtAndAfterItsTime()
    {
        var typeId = new TrackTypeId(90301);
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        TimelineRegistry.Register<FloatRecorder>(typeId);

        // Off at 0 s and on at 1 s; the clip runs to 2 s and holds its end after that.
        var clip = CurveClip("switch", 0f, 2f, new AnimationCurve<float>(
            new[] { Kf(0f, 0f), Kf(1f, 1f) },
            InterpolationMode.Step));
        clip.PostExtrapolation = ClipExtrapolation.Hold;
        var track = Track("Switch", typeId);
        track.AddClip(clip);
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(Asset(4f, new[] { track }), RootBindings());
        player.Play();

        for (int frame = 0; frame < 12; frame++)
        {
            player.Tick(0.25f);
            player.LateUpdate();
        }

        // One value per 0.25 s frame up to 3 s: off before the key at 1 s, on from that key
        // through the clip end at 2 s and the hold after it.
        var recorder = (FloatRecorder)player.Binders[0]!;
        Assert.Equal(new[] { 0f, 0f, 0f, 1f, 1f, 1f, 1f, 1f, 1f, 1f, 1f, 1f }, recorder.Applied);
    }

    private enum Lamp { Off, On, Blinking }

    /// <summary>Records every value the blend coordinator applies to the track.</summary>
    private sealed class FloatRecorder : ITrackBinder<float>
    {
        public readonly List<float> Applied = new();
        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }
        public void Apply(EntityRef entity, float value) => Applied.Add(value);
    }

    /// <summary>
    /// Keys <paramref name="values"/> one second apart from 0 s on a stepped curve, and assert
    /// <paramref name="sample"/> at <paramref name="time"/> returns the value at <paramref name="held"/>.
    /// </summary>
    private static void AssertStepHolds<T>(
        float time, int held, Func<AnimationCurve<T>, float, T> sample, params T[] values)
    {
        var curve = new AnimationCurve<T>(values.Select((value, i) => Kf((float)i, value)), InterpolationMode.Step);
        Assert.Equal(values[held], sample(curve, time));
    }

    // ---------------------------------------------------------------------
    // Single keyframe / empty
    // ---------------------------------------------------------------------

    [Fact]
    public void SingleKeyframe_AnyTime_ReturnsThatValue()
    {
        var f = new AnimationCurve<float>(new[] { Kf(0.5f, 42f) }, InterpolationMode.Linear);
        Assert.Equal(42f, f.Sample(0f), Tol);
        Assert.Equal(42f, f.Sample(1f), Tol);

        var v = new AnimationCurve<Vector3>(new[] { Kf(0f, Vector3.One) }, InterpolationMode.Linear);
        var sampled = v.Sample(999f);
        Assert.True((sampled - Vector3.One).Length() < Tol);

        var q = new AnimationCurve<Quaternion>(new[] { Kf(0f, Quaternion.Identity) }, InterpolationMode.Step);
        var qs = q.Sample(5f);
        Assert.True(MathF.Abs(Quaternion.Dot(qs, Quaternion.Identity)) > 0.999f);
    }

    [Fact]
    public void EmptyCurve_Sample_ReturnsTypeDefault()
    {
        var f = new AnimationCurve<float>(Array.Empty<Keyframe<float>>(), InterpolationMode.Linear);
        Assert.Equal(0f, f.Sample(0f));
        Assert.Equal(0f, f.Duration);

        var v = new AnimationCurve<Vector3>(Array.Empty<Keyframe<Vector3>>(), InterpolationMode.Linear);
        Assert.Equal(Vector3.Zero, v.Sample(1f));

        var q = new AnimationCurve<Quaternion>(Array.Empty<Keyframe<Quaternion>>(), InterpolationMode.Linear);
        Assert.Equal(Quaternion.Identity, q.Sample(1f));
    }

    // ---------------------------------------------------------------------
    // Duration property
    // ---------------------------------------------------------------------

    [Fact]
    public void Duration_ReturnsLastKeyframeTime()
    {
        var curve = new AnimationCurve<float>(
            new[] { Kf(0f, 0f), Kf(1.25f, 1f), Kf(3f, 2f) },
            InterpolationMode.Linear);
        Assert.Equal(3f, curve.Duration, Tol);
    }
}
