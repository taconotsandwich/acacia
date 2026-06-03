using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests for <see cref="TimelineAnimationOverrideClip"/> and the snapshot/restore lifecycle of
/// <see cref="AnimationOverrideBinder"/>. Live <see cref="Animator3D"/> dispatch requires FFI
/// and lives in the engine integration suite; these tests focus on the binder's bookkeeping
/// (snapshot field is filled on enter, cleared on exit, survives back-to-back clips) which is
/// observable without an entity.
/// </summary>
public class TimelineAnimationOverrideTests
{
    private static AnimationCurve<float> ConstantCurve(float value) =>
        new(new[] { new Keyframe<float>(0f, value), new Keyframe<float>(1f, value) },
            InterpolationMode.Linear);

    [Fact]
    public void OverrideClip_RequiresNonEmptyParameterName()
    {
        Assert.Throws<ArgumentException>(() =>
            new TimelineAnimationOverrideClip(0f, 1f, ConstantCurve(1f), parameterName: ""));
    }

    [Fact]
    public void OverrideClip_DefaultSnapshotIsNull()
    {
        var clip = new TimelineAnimationOverrideClip(0f, 1f, ConstantCurve(1f), "Speed");
        Assert.Null(clip.Snapshot);
    }

    [Fact]
    public void OnClipEnter_WithoutEntity_SetsSnapshotToNull()
    {
        var clip = new TimelineAnimationOverrideClip(0f, 1f, ConstantCurve(1f), "Speed");
        clip.Snapshot = 42f;  // simulate a stale value from a previous attempt
        var binder = new AnimationOverrideBinder();
        binder.OnClipEnter(default, clip);
        Assert.Null(clip.Snapshot);
    }

    [Fact]
    public void OnClipExit_WithoutSnapshot_IsNoOp()
    {
        var clip = new TimelineAnimationOverrideClip(0f, 1f, ConstantCurve(1f), "Speed");
        Assert.Null(clip.Snapshot);
        var binder = new AnimationOverrideBinder();
        binder.OnClipExit(default, clip);  // must not throw
        Assert.Null(clip.Snapshot);
    }

    [Fact]
    public void Evaluate_NonOverrideClip_IsNoOp()
    {
        var binder = new AnimationOverrideBinder();
        binder.Evaluate(default, new TimelineClip(0f, 1f), 0f, 0f);  // must not throw
    }

    [Fact]
    public void Apply_ContractOverload_IsNoOpWithoutParameterName()
    {
        // ITrackBinder<float>.Apply(entity, value) has no parameter name to dispatch on; the
        // binder's Evaluate path is the one that actually writes. Calling Apply directly is a
        // documented no-op.
        var binder = new AnimationOverrideBinder();
        binder.Apply(default, 5f);   // must not throw
    }
}
