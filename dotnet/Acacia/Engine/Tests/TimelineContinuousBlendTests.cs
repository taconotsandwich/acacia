using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Blending for Vector2, Vector4 and Color value tracks: the coordinator's weighted sums, and
/// two weighted players driving one property through <see cref="TimelinePlayer"/>'s blend path.
/// </summary>
/// <remarks>
/// The recording binder's <c>Evaluate</c> does nothing, so a value only reaches it when the
/// player posted the sample to <see cref="TimelineBlendCoordinator"/>.
/// </remarks>
public class TimelineContinuousBlendTests
{
    private const float Tol = 1e-5f;
    private const string TestPath = "Test.Property";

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

    // ---------------------------------------------------------------------
    // Coordinator-level math
    // ---------------------------------------------------------------------

    [Fact]
    public void PostVec2_UnequalWeights_NormalizeByTotal()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binder = new RecordingBinder<Vector2>();

        TimelineBlendCoordinator.PostVec2(default, TestPath, Vector2.Zero, 3f, binder);
        TimelineBlendCoordinator.PostVec2(default, TestPath, new Vector2(8f, 4f), 1f, binder);
        TimelineBlendCoordinator.Flush();

        // ((0,0)*3 + (8,4)*1) / (3+1) = (2,1)
        Assert.Equal(1, binder.ApplyCount);
        Assert.Equal(2f, binder.LastApplied.X, Tol);
        Assert.Equal(1f, binder.LastApplied.Y, Tol);
    }

    [Fact]
    public void PostVec4_UnequalWeights_NormalizeByTotal()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binder = new RecordingBinder<Vector4>();

        TimelineBlendCoordinator.PostVec4(default, TestPath, Vector4.Zero, 3f, binder);
        TimelineBlendCoordinator.PostVec4(default, TestPath, new Vector4(4f, 8f, 12f, 16f), 1f, binder);
        TimelineBlendCoordinator.Flush();

        Assert.Equal(1, binder.ApplyCount);
        AssertVec4(new Vector4(1f, 2f, 3f, 4f), binder.LastApplied);
    }

    [Fact]
    public void PostColor_WeightsRgbInLinearLightAndAlphaAsAuthored()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binder = new RecordingBinder<Color>();

        TimelineBlendCoordinator.PostColor(default, TestPath, new Color(0f, 0f, 0f, 0.2f), 3f, binder);
        TimelineBlendCoordinator.PostColor(default, TestPath, new Color(1f, 1f, 1f, 0.6f), 1f, binder);
        TimelineBlendCoordinator.Flush();

        // RGB: linear 0.25 encodes to sRGB 0.537099 (a naive sRGB sum gives 0.25).
        // Alpha: (0.2*3 + 0.6*1) / 4 = 0.3.
        Assert.Equal(1, binder.ApplyCount);
        AssertColor(0.537099f, 0.537099f, 0.537099f, 0.3f, binder.LastApplied);
    }

    [Fact]
    public void PostColor_SinglePost_AppliesTheSameColor()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binder = new RecordingBinder<Color>();
        var color = new Color(0.2f, 0.4f, 0.6f, 0.8f);

        TimelineBlendCoordinator.PostColor(default, TestPath, color, 0.5f, binder);
        TimelineBlendCoordinator.Flush();

        AssertColor(color.R, color.G, color.B, color.A, binder.LastApplied);
    }

    // ---------------------------------------------------------------------
    // Player integration: two players on the same entity, weighted blend
    // ---------------------------------------------------------------------

    [Fact]
    public void TwoPlayers_Vec2Track_BlendByPlayerWeight()
    {
        var (first, second) = BlendTwoPlayers(new TrackTypeId(125), Vector2.Zero, new Vector2(10f, 20f));

        // ((0,0)*0.7 + (10,20)*0.3) / 1.0 = (3,6), applied once through the first poster's binder.
        Assert.Equal(1, first.ApplyCount);
        Assert.Equal(0, second.ApplyCount);
        Assert.Equal(3f, first.LastApplied.X, Tol);
        Assert.Equal(6f, first.LastApplied.Y, Tol);
    }

    [Fact]
    public void TwoPlayers_Vec4Track_BlendByPlayerWeight()
    {
        var (first, second) = BlendTwoPlayers(new TrackTypeId(126), Vector4.Zero, new Vector4(10f, 20f, 30f, 40f));

        Assert.Equal(1, first.ApplyCount);
        Assert.Equal(0, second.ApplyCount);
        AssertVec4(new Vector4(3f, 6f, 9f, 12f), first.LastApplied);
    }

    [Fact]
    public void TwoPlayers_ColorTrack_BlendByPlayerWeightInLinearLight()
    {
        var (first, second) = BlendTwoPlayers(new TrackTypeId(127), Color.Red, Color.Blue);

        // Linear red 0.7 and blue 0.3 encode to sRGB 0.854306 and 0.583831; a naive sRGB
        // blend would give 0.7 and 0.3.
        Assert.Equal(1, first.ApplyCount);
        Assert.Equal(0, second.ApplyCount);
        AssertColor(0.854306f, 0f, 0.583831f, 1f, first.LastApplied);
    }

    // ---------------------------------------------------------------------
    // Helpers
    // ---------------------------------------------------------------------

    /// <summary>
    /// Play two timelines weighted 0.7 / 0.3 whose single track holds <paramref name="first"/>
    /// and <paramref name="second"/> constant, tick both, and flush once.
    /// </summary>
    private static (RecordingBinder<T> First, RecordingBinder<T> Second) BlendTwoPlayers<T>(
        TrackTypeId id,
        T first,
        T second
    )
        where T : struct
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        TimelineRegistry.Register<RecordingBinder<T>>(id);

        var playerA = TimelineTestPlayers.Create(weight: 0.7f);
        var playerB = TimelineTestPlayers.Create(weight: 0.3f);
        playerA.SetTimeline(ConstantAsset(id, first), RootBindings());
        playerB.SetTimeline(ConstantAsset(id, second), RootBindings());

        playerA.Play();
        playerB.Play();
        playerA.Tick(1f);
        playerB.Tick(1f);
        ((ILateUpdate)playerA).LateUpdate(); // flushes; later flushes in the frame are no-ops

        return ((RecordingBinder<T>)playerA.Binders[0]!, (RecordingBinder<T>)playerB.Binders[0]!);
    }

    private static TimelineDefinition ConstantAsset<T>(TrackTypeId id, T value)
    {
        var curve = new Curve<T>(
            new[] { new CurveKey<T>(0f, value), new CurveKey<T>(2f, value) },
            CurveInterpolation.Linear
        );
        var track = Track("V", id);
        track.AddClip(CurveClip("v", 0f, 2f, curve));
        return Asset(2f, new[] { track });
    }

    private static void AssertVec4(Vector4 expected, Vector4 actual)
    {
        Assert.Equal(expected.X, actual.X, Tol);
        Assert.Equal(expected.Y, actual.Y, Tol);
        Assert.Equal(expected.Z, actual.Z, Tol);
        Assert.Equal(expected.W, actual.W, Tol);
    }

    private static void AssertColor(float r, float g, float b, float a, Color actual)
    {
        Assert.Equal(r, actual.R, Tol);
        Assert.Equal(g, actual.G, Tol);
        Assert.Equal(b, actual.B, Tol);
        Assert.Equal(a, actual.A, Tol);
    }
}
