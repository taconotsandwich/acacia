using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenErrorTests
{
    [Fact]
    public void ManagedValidationUsesTheNativeErrorCategories()
    {
        Error(TweenError.InvalidTime, () => TweenClip.Delay(double.NaN));
        Error(TweenError.InvalidTime, () => TweenClip.Delay(-1));
        Error(TweenError.InvalidValue, () => TweenRepeat.Restart(0));
        Error(TweenError.InvalidValue, () =>
            TweenClip.Delay(1).With(new() { Ease = new Ease(new FfiEase { Tag = 200 }) })
        );
        Error(TweenError.InvalidValue, () =>
            TweenClip.To(TweenTarget<Vector3>.Named("value"), new Vector3(float.NaN), 1)
        );
        Error(TweenError.InvalidValue, () =>
            TweenClip.FromTo(TweenTarget<Quaternion>.Named("value"), default, Quaternion.Identity, 1)
        );
        Error(TweenError.TypeMismatch, () => TweenTargets.Axis(TweenTarget<Vector2>.Named("two"), TweenAxis.Z));
        Error(TweenError.MissingBinding, () => TweenTarget<float>.Named(" "));
        Error(TweenError.MissingBinding, () => TweenClip.To(TweenTarget<float>.Named("absent"), 1, 1).Play());
        Error(TweenError.InvalidHandle, TweenHandle.Invalid.Pause);
    }

    [Fact]
    public void BridgeErrorsKeepSpecificCausesAndSuccessClearsTheirDetails()
    {
        if (!NativeFfiFixture.IsAvailable("tween errors", "acacia_tween_last_error", "acacia_test_world_install"))
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        var capacity = new TweenCapacity(1, 1, 8, 1, 8);
        try
        {
            TweenPlugin.Initialize(capacity);
            Error(TweenError.InitializationMismatch, () => TweenPlugin.Initialize(capacity with { Callbacks = 2 }));
            var handle = TweenClip.Delay(1).Play().OnComplete(() => { });
            Assert.Equal(byte.MaxValue, NativeMethods.acacia_tween_last_error());
            Error(TweenError.CapacityExceeded, () => TweenClip.Delay(1).Play());
            Error(TweenError.CapacityExceeded, () => handle.OnTerminated(_ => { }));
            Error(TweenError.InvalidComposition, () => TweenClip.Deserialize("{}"u8));
            handle.Kill();
            TweenPlugin.DrainCallbacks();
            var callback = TweenClip
                .Delay(1)
                .Play()
                .OnTerminated(_ => Error(TweenError.SessionResetInProgress, () => TweenClip.Delay(1).Play()));
            Assert.Empty(TweenPlugin.Reset().Failures);
            Assert.False(callback.IsActive);
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var clip = TweenClip.To(TweenTargets.LocalPosition3D(entity), Vector3.One, 1);
            var active = clip.Play();
            Error(TweenError.ConflictingTarget, () => TweenPreview.Begin(clip));
            active.Kill();
            TweenPlugin.DrainCallbacks();
            Assert.Equal(byte.MaxValue, NativeMethods.acacia_tween_last_error());
        }
        finally
        {
            TweenPlugin.Reset();
            TweenCallbackRegistry.Clear();
            NativeTestFixtures.acacia_test_world_uninstall(world);
        }
    }

    private static void Error(TweenError expected, Action operation) =>
        Assert.Equal(expected, Assert.Throws<TweenException>(operation).Error);
}
