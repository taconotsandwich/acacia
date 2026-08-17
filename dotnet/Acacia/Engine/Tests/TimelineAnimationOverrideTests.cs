using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests for <see cref="TimelineAnimationOverrideClip"/> and the snapshot/restore lifecycle of
/// <see cref="AnimationOverrideBinder"/>. Live <see cref="Animator3D"/> dispatch requires FFI
/// and lives in the engine integration suite; these tests focus on binder-side validation and
/// snapshot bookkeeping that is observable without an entity.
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
            new TimelineAnimationOverrideClip(new TimelineClipId("override"), 0f, 1f, ConstantCurve(1f), parameterName: ""));
    }

    [Fact]
    public void OverrideClip_DefaultSnapshotIsNull()
    {
        var clip = AnimationOverrideClip("override", 0f, 1f, ConstantCurve(1f), "Speed");
        Assert.Null(clip.Snapshot);
    }

    [Fact]
    public void OnClipEnter_WithoutEntity_ThrowsAndClearsSnapshot()
    {
        var clip = AnimationOverrideClip("override", 0f, 1f, ConstantCurve(1f), "Speed");
        clip.Snapshot = 42f;  // simulate a stale value from a previous attempt
        var binder = new AnimationOverrideBinder();
        Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(default, clip));
        Assert.Null(clip.Snapshot);
    }

    [Fact]
    public void OnClipExit_WithoutSnapshot_IsNoOp()
    {
        var clip = AnimationOverrideClip("override", 0f, 1f, ConstantCurve(1f), "Speed");
        Assert.Null(clip.Snapshot);
        var binder = new AnimationOverrideBinder();
        binder.OnClipExit(default, clip);  // must not throw
        Assert.Null(clip.Snapshot);
    }

    [Fact]
    public void Evaluate_NonOverrideClip_Throws()
    {
        var binder = new AnimationOverrideBinder();
        Assert.Throws<ArgumentException>(() =>
            binder.Evaluate(default, Clip("not-override", 0f, 1f), 0f, 0f));
    }

    [Fact]
    public void Apply_ContractOverload_ThrowsWithoutParameterName()
    {
        var binder = new AnimationOverrideBinder();
        Assert.Throws<InvalidOperationException>(() => binder.Apply(default, 5f));
    }
}
