using System.Numerics;
using System.Runtime.CompilerServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenOutputTests
{
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    [Fact]
    public void ColorCapturesTheSameBoundedValueThatWasDelivered()
    {
        WithWorld(() =>
        {
            Color delivered = Color.Clear;
            var target = TweenTargets.Output(Color.Clear, color => delivered = color);
            var first = TweenClip
                .To(target, Color.White, 1, Manual with { Ease = Ease.Back(EaseDirection.Out, 2) })
                .Play();
            TweenPlugin.Advance(.5);
            Assert.Equal(Color.White, delivered);
            first.Kill();
            TweenClip.To(target, Color.Clear, 1, Manual).Play();
            TweenPlugin.Advance(.5);
            Assert.Equal(0.735357f, delivered.R, 5);
            Assert.Equal(0.735357f, delivered.G, 5);
            Assert.Equal(0.735357f, delivered.B, 5);
            Assert.Equal(0.5f, delivered.A, 5);
        });
    }

    [Fact]
    public void OutputSequencesCaptureNativeValuesAndDispatchBeforeCompletion()
    {
        WithWorld(() =>
        {
            var values = new List<float>();
            var target = TweenTargets.Output(0f, values.Add);
            var clip = TweenClip
                .To(target, 10f, 1)
                .Append(TweenClip.Delay(0.5))
                .Append(TweenClip.To(target, 20f, 1))
                .With(Manual);
            var handle = clip.Play();
            Assert.Empty(values);
            TweenPlugin.AdvanceManual(2);
            Assert.Empty(values);
            Assert.Equal(1u, TweenPlugin.DrainCallbacks().Invoked);
            Assert.Equal(new[] { 15f }, values);
            handle.OnComplete(() => Assert.Equal(new[] { 15f, 20f }, values));
            TweenPlugin.Advance(0.5);
            Assert.False(handle.IsActive);
            Assert.Equal(0u, TweenPlugin.GetStatistics().ReservedCallbacks);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            clip.Play();
            TweenPlugin.Advance(0.5);
            Assert.Equal(15f, values[^1]);
        });
    }

    [Fact]
    public void AllSupportedTypesReachTheirTypedSetter()
    {
        WithWorld(() =>
        {
            float scalar = 0;
            Vector2 v2 = default;
            Vector3 v3 = default;
            Vector4 v4 = default;
            Color color = default;
            Quaternion rotation = default;
            var clip = TweenClip
                .To(TweenTargets.Output(2f, v => scalar = v), 10f, 1)
                .Join(TweenClip.To(TweenTargets.Output(Vector2.Zero, v => v2 = v), new Vector2(2, 4), 1))
                .Join(TweenClip.To(TweenTargets.Output(Vector3.Zero, v => v3 = v), new Vector3(2, 4, 6), 1))
                .Join(TweenClip.To(TweenTargets.Output(Vector4.Zero, v => v4 = v), new Vector4(2, 4, 6, 8), 1))
                .Join(TweenClip.To(TweenTargets.Output(Color.Clear, v => color = v), Color.White, 1))
                .Join(
                    TweenClip.To(
                        TweenTargets.Output(Quaternion.Identity, v => rotation = v),
                        Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 2),
                        1
                    )
                )
                .With(Manual);
            clip.Play();
            TweenPlugin.Advance(0.5);
            Assert.Equal(6f, scalar);
            Assert.Equal(new Vector2(1, 2), v2);
            Assert.Equal(new Vector3(1, 2, 3), v3);
            Assert.Equal(new Vector4(1, 2, 3, 4), v4);
            Assert.Equal(0.735357f, color.R, 5);
            Assert.Equal(0.735357f, color.G, 5);
            Assert.Equal(0.735357f, color.B, 5);
            Assert.Equal(0.5f, color.A, 5);
            Assert.True(
                MathF.Abs(Quaternion.Dot(rotation, Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 4)))
                    > .99999f
            );
        });
    }

    [Fact]
    public void ThrowingFirstOutputCannotDiscardOtherValuesOrTheirCleanup()
    {
        WithWorld(() =>
        {
            int calls = 0;
            var first = TweenClip
                .To(TweenTargets.Output(0f, _ => throw new InvalidOperationException("output failed")), 1f, 1, Manual)
                .Play();
            for (int i = 0; i < 63; i++)
                TweenClip.To(TweenTargets.Output(0f, _ => calls++), 1f, 1, Manual).Play();
            TweenPlugin.AdvanceManual(1);
            var report = TweenPlugin.DrainCallbacks();
            Assert.Equal(64u, report.Invoked);
            Assert.Equal(63, calls);
            Assert.Single(report.Failures);
            Assert.Equal(first.Id, report.Failures[0].Playback);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            Assert.Equal(0u, TweenPlugin.GetStatistics().ReservedCallbacks);
            Assert.Equal(0u, TweenPlugin.GetStatistics().PendingNotifications);
        });
    }

    [Fact]
    public void PreviewAndSilentSeekDeliverValuesAndRestoreOriginalState()
    {
        WithWorld(() =>
        {
            Vector2 actual = new(2, 4);
            var target = TweenTargets.Output(actual, value => actual = value);
            int markers = 0;
            var clip = TweenClip
                .To(TweenTargets.Axis(target, TweenAxis.X), 10f, 1)
                .Join(TweenClip.To(TweenTargets.Axis(target, TweenAxis.Y), 20f, 1))
                .Append(TweenClip.Callback(() => markers++))
                .With(Manual);
            using (var preview = TweenPreview.Begin(clip))
            {
                preview.Seek(.5);
                TweenPlugin.DrainCallbacks();
                Assert.Equal(new Vector2(6, 12), actual);
                preview.Seek(.25);
                TweenPlugin.DrainCallbacks();
                Assert.Equal(new Vector2(4, 8), actual);
            }
            TweenPlugin.DrainCallbacks();
            Assert.Equal(new Vector2(2, 4), actual);
            Assert.Equal(0, markers);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            var handle = clip.Play();
            handle.Seek(1);
            TweenPlugin.DrainCallbacks();
            Assert.Equal(new Vector2(10, 20), actual);
            Assert.Equal(0, markers);
            Assert.True(handle.IsActive);
            handle.Kill();
            TweenPlugin.DrainCallbacks();
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void SymbolicClipsBindOutputsAndReplacementUsesSharedIdentity()
    {
        WithWorld(() =>
        {
            float actual = 0;
            var target = TweenTargets.Output(0f, value => actual = value);
            var definition = TweenClip.Deserialize(
                TweenClip.To(TweenTarget<float>.Named("value"), 10f, 1, Manual).Serialize()
            );
            var first = definition.Play(new TweenBindings().BindTarget("value", target));
            var firstWait = first.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(.5);
            Assert.Equal(5f, actual);
            var second = TweenClip.To(target, 20f, 1, Manual).Play();
            TweenPlugin.Advance(.5);
            Assert.Equal(12.5f, actual);
            Assert.Equal(TweenOutcome.Replaced, firstWait.Outcome());
            second.Complete();
            TweenPlugin.DrainCallbacks();
            Assert.Equal(20f, actual);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void ReentrantResetCancelsUndeliveredRuntimeOutputsAndRestoresPreview()
    {
        WithWorld(() =>
        {
            int later = 0;
            TweenClip.To(TweenTargets.Output(0f, _ => TweenPlugin.Reset()), 1f, 1, Manual).Play();
            TweenClip.To(TweenTargets.Output(0f, _ => later++), 1f, 1, Manual).Play();
            TweenPlugin.Advance(1);
            Assert.Equal(0, later);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            float value = 2;
            using var preview = TweenPreview.Begin(
                TweenClip.To(TweenTargets.Output(2f, v => value = v), 10f, 1, Manual)
            );
            preview.Seek(.5);
            TweenPlugin.DrainCallbacks();
            Assert.Equal(6f, value);
            TweenPlugin.Reset();
            Assert.Equal(2f, value);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void CapacityFailureAndRepeatedRetirementReleaseManagedDelegates()
    {
        WithWorld(() =>
        {
            TweenPlugin.Initialize(new TweenCapacity(1, 1, 4, 1, 8));
            var clip = TweenClip.To(TweenTargets.Output(0f, _ => { }), 1f, 1, Manual);
            for (int i = 0; i < 128; i++)
            {
                var handle = clip.Play();
                TweenPlugin.Advance(.25);
                Assert.Equal(TweenError.CapacityExceeded, Assert.Throws<TweenException>(() => clip.Play()).Error);
                handle.Kill();
                TweenPlugin.DrainCallbacks();
                Assert.Equal(0, TweenCallbackRegistry.LiveCount);
                Assert.Equal(0u, TweenPlugin.GetStatistics().ReservedCallbacks);
            }
        });
    }

    [Fact]
    public void AlreadyRunningOutputsCreateNoManagedGarbage()
    {
        WithWorld(() =>
        {
            var handle = TweenClip.To(TweenTargets.Output(0f, static _ => { }), 1f, 100, Manual).Play();
            for (int i = 0; i < 100; i++)
                TweenPlugin.Advance(.01);
            long before = GC.GetAllocatedBytesForCurrentThread();
            for (int i = 0; i < 1000; i++)
                TweenPlugin.Advance(.01);
            long bytes = GC.GetAllocatedBytesForCurrentThread() - before;
            Assert.Equal(0, bytes);
            handle.Kill();
            TweenPlugin.DrainCallbacks();
        });
    }

    [Fact]
    public void ReentrantAdvanceCoalescesUntilTheNextDispatchEpoch()
    {
        WithWorld(() =>
        {
            var values = new List<float>();
            var next = TweenTargets.Output(0f, values.Add);
            TweenClip
                .To(TweenTargets.Output(0f, _ =>
                    {
                        TweenClip.To(next, 1f, 1, Manual).Play();
                        for (int i = 0; i < 4; i++)
                            TweenPlugin.Advance(.125);
                        Assert.Empty(values);
                    }), 1f, 0, Manual)
                .Play();
            TweenPlugin.Advance(0);
            Assert.Empty(values);
            TweenPlugin.DrainCallbacks();
            Assert.Equal(new[] { .5f }, values);
        });
    }

    [Fact]
    public void NativeFailureDoesNotPreventManagedDeliveryAndCleanupInAdvance()
    {
        WithWorld(() =>
        {
            Assert.Equal(StatusCode.Ok, NativeTestFixtures.acacia_test_tween_native_output_failure());
            int calls = 0;
            TweenClip.To(TweenTargets.Output(0f, _ => calls++), 1f, 1, Manual).Play();
            TweenClip
                .To(
                    TweenTargets.Output(0f, _ => throw new InvalidOperationException("managed output failed")),
                    1f,
                    1,
                    Manual
                )
                .Play();
            var error = Assert.Throws<AggregateException>(() => TweenPlugin.Advance(1));
            Assert.Equal(2, error.InnerExceptions.Count);
            Assert.Equal(1, calls);
            Assert.Contains(error.InnerExceptions, e => e.Message == "native output failed");
            Assert.Contains(error.InnerExceptions, e => e.Message == "managed output failed");
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            Assert.Equal(0u, TweenPlugin.GetStatistics().ReservedCallbacks);
        });
    }

    private static void WithWorld(Action action)
    {
        if (!NativeFfiFixture.IsAvailable("tween outputs", "acacia_tween_output_create", "acacia_test_world_install"))
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action();
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
