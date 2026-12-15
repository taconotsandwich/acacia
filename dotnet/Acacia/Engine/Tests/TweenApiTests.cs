// Pure facade checks complement the real native-bridge playback tests.

using System.Numerics;
using Acacia.Engine.Tweening;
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
        Assert.Equal(TweenHandle.Invalid, default(TweenHandle));
        Assert.False(default(TweenHandle).IsActive);
        Assert.Null(default(TweenHandle).GetSnapshot());
    }

    [Fact]
    public void TweenHandle_NonInvalidNotEqualToInvalid()
    {
        // Use reflection-free construction via internal ctor (visible via InternalsVisibleTo).
        var live = new TweenHandle(new TweenId(1, 2, 3));
        Assert.False(live.Equals(TweenHandle.Invalid));
        Assert.True(live != TweenHandle.Invalid);
    }

    [Fact]
    public void TweenHandle_Hashcode_StableAcrossClones()
    {
        var a = new TweenHandle(new TweenId(1, 2, 3));
        var b = a;
        Assert.Equal(a.GetHashCode(), b.GetHashCode());
        Assert.True(a.Equals(b));
    }

    [Fact]
    public void TweenHandle_OperatorEquality_ReflectsValueSemantics()
    {
        var a = new TweenHandle(new TweenId(1, 2, 3));
        var b = new TweenHandle(new TweenId(1, 2, 3));
        var c = new TweenHandle(new TweenId(1, 2, 4));

        Assert.True(a == b);
        Assert.False(a == c);
        Assert.True(a != c);
    }

    [Fact]
    public void Ease_BuiltInTags_MatchSpec()
    {
        Assert.Equal(32, Ease.BuiltInCount);
        Ease[] expected =
        [
            Ease.Linear,
            Ease.InSine,
            Ease.OutSine,
            Ease.InOutSine,
            Ease.InQuad,
            Ease.OutQuad,
            Ease.InOutQuad,
            Ease.InCubic,
            Ease.OutCubic,
            Ease.InOutCubic,
            Ease.InQuart,
            Ease.OutQuart,
            Ease.InOutQuart,
            Ease.InQuint,
            Ease.OutQuint,
            Ease.InOutQuint,
            Ease.InExpo,
            Ease.OutExpo,
            Ease.InOutExpo,
            Ease.InCirc,
            Ease.OutCirc,
            Ease.InOutCirc,
            Ease.InBack,
            Ease.OutBack,
            Ease.InOutBack,
            Ease.InElastic,
            Ease.OutElastic,
            Ease.InOutElastic,
            Ease.InBounce,
            Ease.OutBounce,
            Ease.InOutBounce,
            Ease.Spring,
        ];
        Assert.Equal(expected.Length, Ease.BuiltInAll.Count);
        for (int i = 0; i < expected.Length; i++)
        {
            Assert.Equal(expected[i], Ease.BuiltInAll[i]);
            Assert.True(expected[i].TryGetBuiltInIndex(out byte index));
            Assert.Equal(i, index);
            Assert.Equal(expected[i], Ease.FromBuiltInIndex((byte)i));
        }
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
        Assert.Throws<TweenException>(() => Tween.Position(default, new Vector3(float.NaN, 0f, 0f), 1f));
        Assert.Throws<TweenException>(() => Tween.Position(default, Vector3.Zero, -1f));
        Assert.Throws<TweenException>(() => Tween.Position(default, Vector3.Zero, 1f));
        Assert.Throws<TweenException>(() => Tween.Rotation(default, default, 1f));
        Assert.Throws<TweenException>(() => Tween.Float(default, default, 1f, 1f));
        Assert.Throws<TweenException>(() =>
            Tween.Color(default, default(TweenBinding<Vector4>), new Vector4(float.PositiveInfinity), 1f)
        );
    }

    [Fact]
    public void TweenHandleMutators_RejectInvalidInputsBeforeFfi()
    {
        TweenHandle handle = TweenHandle.Invalid;

        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.FromBuiltInIndex(200));
        Assert.Throws<TweenException>(() =>
            TweenClip.Delay(1).With(new TweenSettings { Ease = new Ease(new FfiEase { Tag = 200 }) })
        );
        Assert.Throws<TweenException>(() => handle.Seek(double.NaN));
        Assert.Throws<TweenException>(() => handle.SetProgress(-1));
        Assert.Throws<TweenException>(() => handle.SetTimeScale(float.PositiveInfinity));
        Assert.Throws<TweenException>(() => TweenClip.Delay(1).With(new TweenSettings { Delay = double.NaN }));
    }

    [Fact]
    public void TweenPluginAndMath_RejectNonFiniteInputs()
    {
        Assert.Throws<TweenException>(() => TweenPlugin.Tick(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenMath.Lerp(float.NaN, 1f, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenMath.InverseLerp(0f, 1f, float.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenMath.LerpUnclamped(0f, 1f, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenMath.Remap(0f, 1f, 0f, float.NaN, 0.5f));
    }
}
