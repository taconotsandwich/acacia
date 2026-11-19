using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests the per-property blending coordinator and its integration with TimelinePlayer.
/// </summary>
/// <remarks>
/// Uses a recording binder so we can read the value that would have been written to the
/// component without an entity. Spec section 8.4: weighted-sum normalization for scalar /
/// vector tracks, chained weighted slerp for quaternion tracks.
/// </remarks>
public class TimelineBlendCoordinatorTests
{
    private const float Tol = 1e-4f;
    private static readonly TrackTypeId TestTypeId = new(uint.MaxValue);
    private const string TestPath = "Test.Property";

    private sealed class RecordingVec3Binder : ITrackBinder<Vector3>
    {
        public Vector3 LastApplied;
        public int ApplyCount;
        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }
        public void Apply(EntityRef entity, Vector3 value)
        {
            LastApplied = value;
            ApplyCount++;
        }
    }

    private sealed class RecordingFloatBinder : ITrackBinder<float>
    {
        public float LastApplied;
        public int ApplyCount;
        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }
        public void Apply(EntityRef entity, float value)
        {
            LastApplied = value;
            ApplyCount++;
        }
    }

    private sealed class RecordingQuatBinder : ITrackBinder<Quaternion>
    {
        public Quaternion LastApplied = Quaternion.Identity;
        public int ApplyCount;
        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }
        public void Apply(EntityRef entity, Quaternion value)
        {
            LastApplied = value;
            ApplyCount++;
        }
    }

    // ---------------------------------------------------------------------
    // Coordinator-level math
    // ---------------------------------------------------------------------

    [Fact]
    public void PostVec3_TwoEqualWeights_BlendsToHalfwayPoint()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binder = new RecordingVec3Binder();

        TimelineBlendCoordinator.PostVec3(default, TestPath, new Vector3(0f, 0f, 0f), 1f, binder);
        TimelineBlendCoordinator.PostVec3(default, TestPath, new Vector3(10f, 20f, 30f), 1f, binder);
        TimelineBlendCoordinator.Flush();

        Assert.Equal(1, binder.ApplyCount);
        Assert.Equal(5f, binder.LastApplied.X, Tol);
        Assert.Equal(10f, binder.LastApplied.Y, Tol);
        Assert.Equal(15f, binder.LastApplied.Z, Tol);
    }

    [Fact]
    public void PostVec3_UnequalWeights_NormalizeByTotal()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binder = new RecordingVec3Binder();

        TimelineBlendCoordinator.PostVec3(default, TestPath, new Vector3(0f, 0f, 0f), 3f, binder);
        TimelineBlendCoordinator.PostVec3(default, TestPath, new Vector3(10f, 0f, 0f), 1f, binder);
        TimelineBlendCoordinator.Flush();

        // (0*3 + 10*1) / (3+1) = 2.5
        Assert.Equal(2.5f, binder.LastApplied.X, Tol);
    }

    [Fact]
    public void PostFloat_WeightedSum_Normalizes()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binder = new RecordingFloatBinder();

        TimelineBlendCoordinator.PostFloat(default, TestPath, 1f, 1f, binder);
        TimelineBlendCoordinator.PostFloat(default, TestPath, 5f, 3f, binder);
        TimelineBlendCoordinator.Flush();

        // (1*1 + 5*3) / (1+3) = 16/4 = 4.0
        Assert.Equal(4f, binder.LastApplied, Tol);
    }

    [Fact]
    public void PostQuaternion_TwoEqualWeights_ChainedSlerpYieldsMidpoint()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binder = new RecordingQuatBinder();

        var a = Quaternion.Identity;
        var b = Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 2f);

        TimelineBlendCoordinator.PostQuaternion(default, TestPath, a, 1f, binder);
        TimelineBlendCoordinator.PostQuaternion(default, TestPath, b, 1f, binder);
        TimelineBlendCoordinator.Flush();

        var expected = Quaternion.Slerp(a, b, 0.5f);
        float dot = MathF.Abs(Quaternion.Dot(binder.LastApplied, expected));
        Assert.True(dot > 0.999f, $"chained slerp should match Slerp(a, b, 0.5), dot={dot}");
    }

    [Fact]
    public void Post_ZeroWeight_IgnoredEntirely()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binder = new RecordingVec3Binder();

        TimelineBlendCoordinator.PostVec3(default, TestPath, new Vector3(99f, 99f, 99f), 0f, binder);
        TimelineBlendCoordinator.Flush();
        Assert.Equal(0, binder.ApplyCount);   // no pool created, nothing applied
    }

    [Fact]
    public void Flush_OnEmptyQueue_IsNoOp()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineBlendCoordinator.Flush();   // must not throw
        Assert.Equal(0, TimelineBlendCoordinator.PendingPoolCount);
    }

    [Fact]
    public void PlayExitResetDropsPendingBlendWithoutApplyingBinder()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binder = new RecordingVec3Binder();
        TimelineBlendCoordinator.PostVec3(default, TestPath, Vector3.One, 1f, binder);

        TimelineBlendCoordinator.ResetForPlayExit();
        TimelineBlendCoordinator.Flush();

        Assert.Equal(0, TimelineBlendCoordinator.PendingPoolCount);
        Assert.Equal(0, binder.ApplyCount);
    }

    [Fact]
    public void DifferentPropertyPaths_BlendIndependently()
    {
        TimelineBlendCoordinator.ResetForTests();
        var binderA = new RecordingVec3Binder();
        var binderB = new RecordingVec3Binder();

        TimelineBlendCoordinator.PostVec3(default, "Transform3D.LocalPosition",
            new Vector3(1f, 0f, 0f), 1f, binderA);
        TimelineBlendCoordinator.PostVec3(default, "Transform3D.LocalScale",
            new Vector3(0f, 1f, 0f), 1f, binderB);
        Assert.Equal(2, TimelineBlendCoordinator.PendingPoolCount);

        TimelineBlendCoordinator.Flush();
        Assert.Equal(new Vector3(1f, 0f, 0f), binderA.LastApplied);
        Assert.Equal(new Vector3(0f, 1f, 0f), binderB.LastApplied);
    }

    [Fact]
    public void SamePropertyPath_DifferentBinderClasses_BlendTogether()
    {
        // Spec section 8.4 wants two custom binder classes targeting the same property to
        // participate in the same weighted blend. The previous (entity, TrackTypeId) key
        // routed them into separate pools; the new property-path key makes them collide
        // correctly. Two distinct binder INSTANCES both returning "Transform3D.LocalPosition"
        // share a pool.
        TimelineBlendCoordinator.ResetForTests();
        var customA = new RecordingVec3Binder();
        var customB = new RecordingVec3Binder();

        TimelineBlendCoordinator.PostVec3(default, "Transform3D.LocalPosition",
            new Vector3(2f, 0f, 0f), 1f, customA);
        TimelineBlendCoordinator.PostVec3(default, "Transform3D.LocalPosition",
            new Vector3(8f, 0f, 0f), 1f, customB);

        Assert.Equal(1, TimelineBlendCoordinator.PendingPoolCount);   // one pool
        TimelineBlendCoordinator.Flush();
        // The first binder posted wins the Binder slot in the accumulator. Both binders
        // would receive the same value if the user had set them up identically; here we
        // verify exactly one Apply call landed.
        int totalApplies = customA.ApplyCount + customB.ApplyCount;
        Assert.Equal(1, totalApplies);
    }

    // ---------------------------------------------------------------------
    // Player integration: two players on the same entity, weighted blend
    // ---------------------------------------------------------------------

    [Fact]
    public void TwoPlayersOnSameTypeId_BlendByPlayerWeight()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        var id = new TrackTypeId(123);
        TimelineRegistry.Register<RecordingVec3Binder>(id);

        // Two timelines, each with a constant-value Vec3 curve. Constant curves let us assert
        // purely on the blend formula without the per-clip lerp folding into the result.
        var assetA = MakeVec3Asset(id, constantValue: new Vector3(0f, 0f, 0f));
        var assetB = MakeVec3Asset(id, constantValue: new Vector3(10f, 10f, 10f));

        var playerA = TimelineTestPlayers.Create(weight: 0.7f);
        var playerB = TimelineTestPlayers.Create(weight: 0.3f);
        playerA.SetTimeline(assetA, RootBindings());
        playerB.SetTimeline(assetB, RootBindings());

        playerA.Play();
        playerB.Play();
        playerA.Tick(1f);   // posts (0,0,0) with weight 0.7
        playerB.Tick(1f);   // posts (10,10,10) with weight 0.3
        playerA.LateUpdate(); // flushes; subsequent flushes are no-ops

        // Expected: ((0,0,0)*0.7 + (10,10,10)*0.3) / 1.0 = (3,3,3), applied once through the
        // binder of playerA, which posted first; playerB's own binder receives nothing.
        var binderA = (RecordingVec3Binder)playerA.Binders[0]!;
        var binderB = (RecordingVec3Binder)playerB.Binders[0]!;
        Assert.Equal(3f, binderA.LastApplied.X, Tol);
        Assert.Equal(3f, binderA.LastApplied.Y, Tol);
        Assert.Equal(3f, binderA.LastApplied.Z, Tol);
        Assert.Equal(1, binderA.ApplyCount);
        Assert.Equal(0, binderB.ApplyCount);
    }

    [Fact]
    public void ZeroWeightPlayer_DoesNotDivideByZero_HoldsOtherPlayer()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        var id = new TrackTypeId(124);
        TimelineRegistry.Register<RecordingVec3Binder>(id);

        var assetA = MakeVec3Asset(id, constantValue: new Vector3(5f, 0f, 0f));
        var assetB = MakeVec3Asset(id, constantValue: new Vector3(99f, 0f, 0f));

        var playerA = TimelineTestPlayers.Create(weight: 1f);
        var playerB = TimelineTestPlayers.Create(weight: 0f);
        playerA.SetTimeline(assetA, RootBindings());
        playerB.SetTimeline(assetB, RootBindings());

        playerA.Play();
        playerB.Play();
        playerA.Tick(1f);
        playerB.Tick(1f);
        playerA.LateUpdate();

        // Zero-weight player contributes nothing; final value is purely playerA's.
        Assert.Equal(5f, ((RecordingVec3Binder)playerA.Binders[0]!).LastApplied.X, Tol);
        Assert.Equal(0, ((RecordingVec3Binder)playerB.Binders[0]!).ApplyCount);
    }

    // ---------------------------------------------------------------------
    // Helpers
    // ---------------------------------------------------------------------

    /// <summary>
    /// Build a timeline whose single Vec3 track samples to <paramref name="constantValue"/>
    /// at every time during the clip range. Using a constant curve sidesteps the lerp math so
    /// the test asserts purely on the blend formula.
    /// </summary>
    private static TimelineDefinition MakeVec3Asset(TrackTypeId id, Vector3 constantValue)
    {
        var curve = new AnimationCurve<Vector3>(
            new[]
            {
                new Keyframe<Vector3>(0f, constantValue),
                new Keyframe<Vector3>(2f, constantValue),
            },
            InterpolationMode.Linear);
        var track = Track("V", id);
        track.AddClip(CurveClip("v", 0f, 2f, curve));
        return Asset(2f, new[] { track });
    }
}
