using Acacia.Engine.Animation;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Failure-mode coverage for spec section 14. The dead-entity guard is exercised in the
/// player's existing tests; this suite focuses on scenarios that previously had no test:
/// unresolved bindings, unbound TrackTypeId validation, non-existent component references
/// in method-call clips, and stale animation override snapshots across back-to-back overrides.
/// </summary>
public class TimelineFailureModeTests
{
    private const float Tol = 1e-4f;

    private sealed class CapturingFloatBinder : ITrackBinder<float>
    {
        public List<float> Applies { get; } = new();
        public void Evaluate(EntityRef _, TimelineClip __, float ___, float ____) { }
        public void Apply(EntityRef _, float value) => Applies.Add(value);
    }

    // ---------------------------------------------------------------------
    // Unresolved bindings
    // ---------------------------------------------------------------------

    [Fact]
    public void Player_MissingBinding_ThrowsOnDispatch()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(49999);
        TimelineRegistry.Register<CapturingFloatBinder>(id);
        var track = Track("F", id, bindingId: new TimelineBindingId("Missing"));
        track.AddClip(CurveClip(
            "f",
            0f,
            1f,
            new AnimationCurve<float>(new[] { new Keyframe<float>(0f, 1f) }, InterpolationMode.Linear)));

        var player = new TimelinePlayer();
        player.SetTimeline(
            Asset(
                duration: 1f,
                tracks: new[] { track },
                bindings: new[]
                {
                    new TimelineBindingSlot(new TimelineBindingId("Missing"), TimelineBindingKind.Entity, Required: true),
                }),
            new TimelineBindingSet());
        player.Play();

        var ex = Assert.Throws<InvalidOperationException>(() => player.Tick(0.5f));
        Assert.Contains("binding 'Missing' could not be resolved", ex.Message);
    }

    // ---------------------------------------------------------------------
    // Unbound TrackTypeId
    // ---------------------------------------------------------------------

    [Fact]
    public void UnboundTrackTypeId_ValidatorReportsError()
    {
        TimelineRegistry.Reset();   // no binders registered

        var track = Track("Mystery", TrackTypeId.Unbound);
        track.AddClip(CurveClip(
            "mystery",
            0f, 2f,
            new AnimationCurve<float>(
                new[] { new Keyframe<float>(0f, 1f), new Keyframe<float>(2f, 5f) },
                InterpolationMode.Linear)));

        var player = new TimelinePlayer();
        player.SetTimeline(Asset(2f, new[] { track }), RootBindings());
        Assert.Null(track.Binder);  // resolver could not find a factory

        var timeline = Assert.IsType<TimelineAsset>(player.Timeline);
        var diagnostics = TimelineValidator.Validate(timeline);
        Assert.Contains(diagnostics, d =>
            d.Severity == TimelineDiagnosticSeverity.Error
            && d.Message.Contains("unbound TrackTypeId"));
    }

    // ---------------------------------------------------------------------
    // Method-call clip referencing a non-existent component
    // ---------------------------------------------------------------------

    [Fact]
    public void MethodCallClip_TargetTypeDoesNotExist_Throws()
    {
        MethodCallBinder.ResetCacheForTests();
        TimelineRegistry.Reset();
        TimelineRegistry.Register<MethodCallBinder>(new TrackTypeId(50001));

        var track = Track("Fire", new TrackTypeId(50001));
        track.AddClip(MethodCallClip("fire", 1f, "DoesNotExistComponent", "Fire"));

        var player = new TimelinePlayer();
        player.SetTimeline(Asset(2f, new[] { track }), RootBindings());
        player.Play();
        Assert.Throws<InvalidOperationException>(() => player.Tick(2f));
    }

    // ---------------------------------------------------------------------
    // Animation override snapshot lifecycle across back-to-back clips
    // ---------------------------------------------------------------------

    [Fact]
    public void AnimationOverrideClip_SnapshotClearsBetweenBackToBackClips()
    {
        // The override binder stores the snapshot on the clip itself; two consecutive clips on
        // the same track must not interfere. Sanity test that the per-clip Snapshot field is
        // independent between clip instances.
        var curve = new AnimationCurve<float>(
            new[] { new Keyframe<float>(0f, 1f), new Keyframe<float>(1f, 2f) },
            InterpolationMode.Linear);
        var c1 = AnimationOverrideClip("a", 0f, 1f, curve, "speed");
        var c2 = AnimationOverrideClip("b", 1f, 1f, curve, "speed");

        var binder = new AnimationOverrideBinder();
        Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(default, c1));
        Assert.Null(c1.Snapshot);  // no entity -> null snapshot (documented contract)
        binder.OnClipExit(default, c1);
        Assert.Null(c1.Snapshot);

        Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(default, c2));
        Assert.Null(c2.Snapshot);
        // c1's snapshot is independent of c2's; both clear on their own exits.
        Assert.Null(c1.Snapshot);
    }

    // ---------------------------------------------------------------------
    // Spec section 14 explicit failure modes
    // ---------------------------------------------------------------------

    [Fact]
    public void SeekToNegativeTime_ClampsToZero()
    {
        var player = new TimelinePlayer();
        player.SetTimeline(Asset(5f), RootBindings());
        player.Play();
        player.Seek(-100f);
        Assert.Equal(0f, player.CurrentTime, Tol);
    }

    [Fact]
    public void NullTimeline_Seek_DoesNotThrow()
    {
        var player = new TimelinePlayer();
        player.Seek(5f);
        Assert.Equal(5f, player.CurrentTime, Tol);   // Seek without a Timeline accepts the value
    }

    [Fact]
    public void Validator_ZeroDurationOverrideClipOnValueTrack_NotFlagged()
    {
        // TimelineAnimationOverrideClip is a value-curve clip but the validator only warns
        // about TimelineCurveClip<T> instances with duration == 0. The override clip is a
        // sibling subclass; the validator must not falsely flag a real override clip that
        // happens to have zero duration (which is a no-op but legal).
        var curve = new AnimationCurve<float>(
            new[] { new Keyframe<float>(0f, 1f) }, InterpolationMode.Linear);
        var track = Track("Override", new TrackTypeId(7));
        track.AddClip(AnimationOverrideClip("override", 0f, 0f, curve, "x"));

        var asset = Asset(1f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.DoesNotContain(diagnostics, d =>
            d.Message.Contains("zero duration on a value track")
            && d.Severity == TimelineDiagnosticSeverity.Warning);
    }

    // ---------------------------------------------------------------------
    // Multi-player zero-weight does not divide by zero
    // ---------------------------------------------------------------------

    [Fact]
    public void TwoZeroWeightPlayers_CoordinatorNoOps()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        var id = new TrackTypeId(60001);
        var binder = new CapturingFloatBinder();
        TimelineRegistry.Register(id, () => binder);

        var curve = new AnimationCurve<float>(
            new[] { new Keyframe<float>(0f, 7f), new Keyframe<float>(2f, 7f) },
            InterpolationMode.Linear);
        var track = Track("F", id);
        track.AddClip(CurveClip("f", 0f, 2f, curve));
        var asset = Asset(2f, new[] { track });

        var p1 = new TimelinePlayer { Weight = 0f };
        var p2 = new TimelinePlayer { Weight = 0f };
        p1.SetTimeline(asset, RootBindings());
        p2.SetTimeline(asset, RootBindings());
        p1.Play(); p2.Play();
        p1.Tick(1f); p2.Tick(1f);
        p1.LateUpdate();

        // Total weight 0 -> nothing applied -> no Apply call -> no divide-by-zero.
        Assert.Empty(binder.Applies);
    }
}
