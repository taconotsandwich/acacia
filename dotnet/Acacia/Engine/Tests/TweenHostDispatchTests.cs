using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenHostDispatchTests
{
    [ThreadStatic]
    private static Exception? _crossingError;

    [Fact]
    public unsafe void HostDispatchLendsTheWorldToReentrantUserCallbacks()
    {
        Assert.True(
            NativeFfiFixture.IsAvailable(
                "tween host dispatch",
                "acacia_test_tween_host_dispatch",
                "acacia_test_world_install"
            )
        );
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            List<string> calls = [];
            var manual = new TweenSettings { Clock = TweenClock.Manual };
            void Reenter(string kind)
            {
                Assert.NotEqual(0ul, NativeMethods.acacia_node_create_with_dimension(2).Bits);
                var child = TweenClip.Delay(1).With(manual).Play();
                Assert.True(child.IsActive);
                child.Kill();
                calls.Add(kind);
            }
            var output = TweenTargets.Output(0f, _ => Reenter("output"));
            var handle = TweenClip
                .To(output, 1f, 1, manual)
                .Join(TweenClip.Callback(() => Reenter("marker")))
                .With(manual)
                .Play()
                .OnComplete(() => Reenter("complete"))
                .OnTerminated(_ => Reenter("terminated"));
            var wait = handle.WaitAsync(TestContext.Current.CancellationToken);
            _crossingError = null;
            delegate* unmanaged[Cdecl]<void> callback = &Drain;
            Assert.Equal(StatusCode.Ok, NativeTestFixtures.acacia_test_tween_host_dispatch((IntPtr)callback));
            Assert.Null(_crossingError);
            Assert.Equal(["complete", "marker", "output", "terminated"], calls.Order());
            Assert.Equal(TweenOutcome.Completed, wait.Outcome());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Drain()
    {
        try
        {
            TweenPlugin.DrainCompletions();
        }
        catch (Exception error)
        {
            _crossingError = error;
        }
    }
}
