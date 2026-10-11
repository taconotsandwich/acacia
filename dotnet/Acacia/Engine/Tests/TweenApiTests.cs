// Native-bridge tests (PhaseGate_CallbackIsolation, PhaseGate_GcFreeHotPath)
// require a loaded acacia_ffi shared library; the test runner here does not
// load native, so those phase-gate items are covered by the Rust tween FFI
// suite in crates/acacia-tween/tests/integration/ffi.rs. The tests below
// exercise the pure C# layer: handle equality, enum discriminants, TweenMath,
// and the callback side table.

using Acacia.Engine.Tweening;
using System.Numerics;
using Xunit;

namespace Acacia.Engine.Tests;

public class TweenApiTests : IDisposable
{
    public TweenApiTests()
    {
        TweenCallbackRegistry.Clear();
    }

    public void Dispose()
    {
        TweenCallbackRegistry.Clear();
    }

    [Fact]
    public void TweenHandle_InvalidEquatesToInvalid()
    {
        Assert.True(TweenHandle.Invalid.Equals(TweenHandle.Invalid));
        Assert.True(TweenHandle.Invalid == TweenHandle.Invalid);
    }

    [Fact]
    public void TweenHandle_NonInvalidNotEqualToInvalid()
    {
        // Use reflection-free construction via internal ctor (visible via InternalsVisibleTo).
        var live = new TweenHandle(0, 0);
        Assert.False(live.Equals(TweenHandle.Invalid));
        Assert.True(live != TweenHandle.Invalid);
    }

    [Fact]
    public void TweenHandle_Hashcode_StableAcrossClones()
    {
        var a = new TweenHandle(7, 13);
        var b = new TweenHandle(7, 13);
        Assert.Equal(a.GetHashCode(), b.GetHashCode());
        Assert.True(a.Equals(b));
    }

    [Fact]
    public void TweenHandle_OperatorEquality_ReflectsValueSemantics()
    {
        var a = new TweenHandle(1, 2);
        var b = new TweenHandle(1, 2);
        var c = new TweenHandle(1, 3);

        Assert.True(a == b);
        Assert.False(a == c);
        Assert.True(a != c);
    }

    [Fact]
    public void Ease_Discriminants_MatchSpec()
    {
        Assert.Equal(0, (byte)Ease.Linear);
        Assert.Equal(1, (byte)Ease.InSine);
        Assert.Equal(2, (byte)Ease.OutSine);
        Assert.Equal(3, (byte)Ease.InOutSine);
        Assert.Equal(4, (byte)Ease.InQuad);
        Assert.Equal(5, (byte)Ease.OutQuad);
        Assert.Equal(6, (byte)Ease.InOutQuad);
        Assert.Equal(7, (byte)Ease.InCubic);
        Assert.Equal(8, (byte)Ease.OutCubic);
        Assert.Equal(9, (byte)Ease.InOutCubic);
        Assert.Equal(10, (byte)Ease.InQuart);
        Assert.Equal(11, (byte)Ease.OutQuart);
        Assert.Equal(12, (byte)Ease.InOutQuart);
        Assert.Equal(13, (byte)Ease.InExpo);
        Assert.Equal(14, (byte)Ease.OutExpo);
        Assert.Equal(15, (byte)Ease.InOutExpo);
        Assert.Equal(16, (byte)Ease.InBack);
        Assert.Equal(17, (byte)Ease.OutBack);
        Assert.Equal(18, (byte)Ease.InOutBack);
        Assert.Equal(19, (byte)Ease.InElastic);
        Assert.Equal(20, (byte)Ease.OutElastic);
        Assert.Equal(21, (byte)Ease.InOutElastic);
        Assert.Equal(22, (byte)Ease.InBounce);
        Assert.Equal(23, (byte)Ease.OutBounce);
        Assert.Equal(24, (byte)Ease.InOutBounce);
        Assert.Equal(25, (byte)Ease.Spring);
    }

    [Fact]
    public void LoopMode_Discriminants()
    {
        Assert.Equal(0, (byte)LoopMode.Once);
        Assert.Equal(1, (byte)LoopMode.Loop);
        Assert.Equal(2, (byte)LoopMode.PingPong);
    }

    [Fact]
    public void TweenMath_Lerp_Clamped()
    {
        Assert.Equal(5f, TweenMath.Lerp(0f, 10f, 0.5f));
        Assert.Equal(0f, TweenMath.Lerp(0f, 10f, -1f));
        Assert.Equal(10f, TweenMath.Lerp(0f, 10f, 2f));
    }

    [Fact]
    public void TweenMath_InverseLerp_HandlesZeroRange()
    {
        Assert.Equal(0f, TweenMath.InverseLerp(5f, 5f, 5f));
        Assert.Equal(0f, TweenMath.InverseLerp(5f, 5f, 99f));
        Assert.Equal(0.25f, TweenMath.InverseLerp(0f, 4f, 1f));
    }

    [Fact]
    public void TweenMath_LerpUnclamped_Unbounded()
    {
        Assert.Equal(-10f, TweenMath.LerpUnclamped(0f, 10f, -1f));
        Assert.Equal(20f, TweenMath.LerpUnclamped(0f, 10f, 2f));
    }

    [Fact]
    public void TweenMath_Remap_BasicCase()
    {
        Assert.Equal(50f, TweenMath.Remap(0f, 10f, 0f, 100f, 5f));
        Assert.Equal(0f, TweenMath.Remap(0f, 10f, 0f, 100f, 0f));
        Assert.Equal(100f, TweenMath.Remap(0f, 10f, 0f, 100f, 10f));
    }

    [Fact]
    public void TweenCallbackRegistry_RegisterTakeRoundTrip()
    {
        int hits = 0;
        Action callback = () => hits++;

        ulong id = TweenCallbackRegistry.Register(callback);
        Assert.NotEqual(0UL, id);

        Action? retrieved = TweenCallbackRegistry.Take(id);
        Assert.NotNull(retrieved);
        retrieved!.Invoke();
        Assert.Equal(1, hits);
    }

    [Fact]
    public void TweenCallbackRegistry_Take_Zero_ReturnsNull()
    {
        TweenCallbackRegistry.Register(() => { });
        Assert.Null(TweenCallbackRegistry.Take(0));
    }

    [Fact]
    public void TweenCallbackRegistry_Take_Unknown_ReturnsNull()
    {
        Assert.Null(TweenCallbackRegistry.Take(999));
    }

    [Fact]
    public void TweenCallbackRegistry_Take_RemovesEntry()
    {
        ulong id = TweenCallbackRegistry.Register(() => { });
        int before = TweenCallbackRegistry.LiveCount;
        TweenCallbackRegistry.Take(id);
        int after = TweenCallbackRegistry.LiveCount;
        Assert.Equal(before - 1, after);
    }

    [Fact]
    public void TweenCallbackRegistry_DistinctRegistrationsGetDistinctIds()
    {
        ulong a = TweenCallbackRegistry.Register(() => { });
        ulong b = TweenCallbackRegistry.Register(() => { });
        ulong c = TweenCallbackRegistry.Register(() => { });
        Assert.NotEqual(a, b);
        Assert.NotEqual(b, c);
        Assert.NotEqual(a, c);
    }

    [Fact]
    public void TweenCallbackRegistry_PlayExitResetDropsCallbacksWithoutReusingIds()
    {
        ulong abandonedId = TweenCallbackRegistry.Register(() => { });

        TweenCallbackRegistry.ResetForPlayExit();

        Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        Assert.Null(TweenCallbackRegistry.Take(abandonedId));

        ulong nextId = TweenCallbackRegistry.Register(() => { });
        Assert.True(nextId > abandonedId);
    }

    [Fact]
    public void TweenCreation_RejectsInvalidInputsBeforeFfi()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Tween.Position(default, new Vector3(float.NaN, 0f, 0f), 1f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Tween.Position(default, Vector3.Zero, -1f));
        Assert.Throws<InvalidEntityException>(
            () => Tween.Position(default, Vector3.Zero, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Tween.Rotation(default, default, 1f));
        Assert.Throws<ArgumentException>(
            () => Tween.Float(default, default, 1f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Tween.Color(default, new TweenBinding(1, 0), new Vector4(float.PositiveInfinity), 1f));
    }

    [Fact]
    public void TweenHandleMutators_RejectInvalidInputsBeforeFfi()
    {
        TweenHandle handle = TweenHandle.Invalid;

        Assert.Throws<ArgumentOutOfRangeException>(() => handle.SetEase((Ease)200));
        Assert.Throws<ArgumentOutOfRangeException>(() => handle.SetDelay(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => handle.SetLoops(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => handle.SetLoops(1, (LoopMode)200));
        Assert.Throws<ArgumentOutOfRangeException>(() => handle.SetFrom(new Vector3(0f, float.NaN, 0f)));
    }

    [Fact]
    public void TweenPluginAndMath_RejectNonFiniteInputs()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenPlugin.Tick(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenMath.Lerp(float.NaN, 1f, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenMath.InverseLerp(0f, 1f, float.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenMath.LerpUnclamped(0f, 1f, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenMath.Remap(0f, 1f, 0f, float.NaN, 0.5f));
    }
}
