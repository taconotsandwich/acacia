using System.Reflection;
using Acacia.Engine;
using Xunit;

namespace Acacia.Testing.Tests;

[Collection("Engine event loop")]
public sealed class TestEventProbeTests
{
    private sealed record Delivered(int Value);

    [Fact]
    public void ProbeCapturesTheNormalBatchOnceAndFreezesAtCompletion()
    {
        using var loop = new EngineLoop();
        ulong frame = 0;
        var context = new TestContext(_ => throw new InvalidOperationException(), () => (frame, frame * 2));
        var probe = context.WatchEvents<Delivered>();
        Assert.Empty(probe.Entries);
        Events.Send(new Delivered(1));
        loop.Swap();
        frame++;
        context.CaptureEvents();
        probe.ExpectValues([new Delivered(1)]);
        probe.ExpectCount(1);
        Assert.Equal(1, Events.Read<Delivered>().Count);
        context.CaptureEvents();
        Assert.Equal(1, probe.Count);
        Events.Send(new Delivered(2));
        loop.Swap();
        frame++;
        context.StopEventCapture();
        Assert.Collection(
            probe.Entries,
            first =>
            {
                Assert.Equal(1UL, first.Frame);
                Assert.Equal(2UL, first.FixedTick);
            },
            second =>
            {
                Assert.Equal(2UL, second.Frame);
                Assert.Equal(4UL, second.FixedTick);
            }
        );
        Events.Send(new Delivered(3));
        loop.Swap();
        frame++;
        context.CaptureEvents();
        probe.ExpectValues([new Delivered(1), new Delivered(2)]);
        Assert.Equal(new Delivered(3), Events.Read<Delivered>()[0]);
        Assert.Throws<InvalidOperationException>(() => context.WatchEvents<Delivered>());
    }

    [Fact]
    public void FrameContinuationsSeeEventsBeforePollAndCancellationFinishesCaptureAfterTeardown()
    {
        using var loop = new EngineLoop();
        ulong frame = 0;
        var context = new TestContext(_ => throw new InvalidOperationException(), () => (frame, frame));
        EventProbe<Delivered>? probe = null;
        int bodyMutations = 0;
        var execution = new TestExecution(
            TestExecutionTests.Definition(() =>
                new TestInvocation(
                    async test =>
                    {
                        probe = test.WatchEvents<Delivered>();
                        await Engine.Acacia.NextFrame();
                        probe.ExpectValues([new Delivered(1)]);
                        await Engine.Acacia.NextFrame();
                        bodyMutations++;
                    },
                    [],
                    [
                        async test =>
                        {
                            await test.Wait.Frames(2);
                            probe!.ExpectValues([new Delivered(1), new Delivered(2), new Delivered(3)]);
                        },
                    ]
                )
            ),
            context
        );
        execution.Start();
        Advance(1);
        Assert.Empty(execution.Failures);
        execution.Cancel();
        Advance(2);
        Assert.Equal("running", execution.Status);
        Advance(3);
        Assert.Equal("canceled", execution.Status);
        Assert.Empty(execution.Failures);
        Assert.Equal(0, bodyMutations);
        Advance(4);
        Assert.Equal(3, probe!.Count);

        void Advance(int value)
        {
            Events.Send(new Delivered(value));
            loop.Swap();
            frame++;
            loop.Tick();
            context.CaptureEvents();
        }
    }

    internal sealed class EngineLoop : IDisposable
    {
        private const BindingFlags Flags = BindingFlags.Static | BindingFlags.NonPublic;
        private readonly Action _clearEvents = typeof(Events)
            .GetMethod("ClearForTests", Flags)!
            .CreateDelegate<Action>();
        private readonly Action _clearScheduler;
        public Action Swap { get; } = typeof(Events).GetMethod("Swap", Flags)!.CreateDelegate<Action>();
        public Action Tick { get; }

        public EngineLoop()
        {
            Type scheduler = typeof(Engine.Acacia).Assembly.GetType("Acacia.Engine.ContinuationScheduler")!;
            _clearScheduler = scheduler.GetMethod("Clear", Flags)!.CreateDelegate<Action>();
            Tick = scheduler.GetMethod("Tick", Flags)!.CreateDelegate<Action>();
            _clearEvents();
            _clearScheduler();
        }

        public void Dispose()
        {
            _clearScheduler();
            _clearEvents();
        }
    }
}
