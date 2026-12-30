using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("Acacia HTTP")]
public sealed class ManagedServiceStartGateTests : IDisposable
{
    public ManagedServiceStartGateTests()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
    }

    public void Dispose()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
    }

#if ACACIA_BROWSER
    [Fact]
    public async Task Browser_BlockAndWaitWithActiveAdmissionFailsWithoutWaiting()
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();

        Task<Exception> attempt = Task.Run(() => Record.Exception(ManagedServiceStartGate.BlockAndWait));
        InvalidOperationException failure = Assert.IsType<InvalidOperationException>(
            await attempt.WaitAsync(TimeSpan.FromMilliseconds(250), TestContext.Current.CancellationToken)
        );

        Assert.Contains("browser play shutdown", failure.Message, StringComparison.Ordinal);
        Assert.True(ManagedServiceStartGate.IsBlockedForTests);
        Assert.Throws<InvalidOperationException>(() => ManagedServiceStartGate.Enter());
    }

    [Fact]
    public async Task Browser_BeginGenerationWithActiveAdmissionFailsWithoutWaiting()
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        int predicateCalls = 0;
        int subsystemStarts = 0;

        Task<Exception?> attempt = Task.Run(() =>
            Record.Exception(() =>
                ManagedServiceStartGate.BeginGeneration(
                    () =>
                    {
                        Interlocked.Increment(ref predicateCalls);
                        return true;
                    },
                    () => Interlocked.Increment(ref subsystemStarts)
                )
            )
        );
        InvalidOperationException failure = Assert.IsType<InvalidOperationException>(
            await attempt.WaitAsync(TimeSpan.FromMilliseconds(250), TestContext.Current.CancellationToken)
        );

        Assert.Contains("browser play startup", failure.Message, StringComparison.Ordinal);
        Assert.Equal(0, Volatile.Read(ref predicateCalls));
        Assert.Equal(0, Volatile.Read(ref subsystemStarts));
        Assert.True(ManagedServiceStartGate.IsBlockedForTests);
        Assert.Throws<InvalidOperationException>(() => ManagedServiceStartGate.Enter());
    }
#endif

    [Fact]
    public async Task BeginGeneration_SupersededDuringPredicate_DoesNotStartSubsystems()
    {
        var predicateEntered = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var releasePredicate = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        int subsystemStarts = 0;

        Task<Exception?> begin = Task.Run(() =>
            Record.Exception(() =>
                ManagedServiceStartGate.BeginGeneration(
                    () =>
                    {
                        predicateEntered.TrySetResult(true);
                        releasePredicate.Task.GetAwaiter().GetResult();
                        return true;
                    },
                    () => Interlocked.Increment(ref subsystemStarts)
                )
            )
        );

        try
        {
            await predicateEntered.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
            await Task.Run(ManagedServiceStartGate.BlockAndWait, TestContext.Current.CancellationToken)
                .WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
            releasePredicate.TrySetResult(true);

            InvalidOperationException failure = Assert.IsType<InvalidOperationException>(
                await begin.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken)
            );
            Assert.Contains("superseded", failure.Message, StringComparison.OrdinalIgnoreCase);
            Assert.Equal(0, Volatile.Read(ref subsystemStarts));
            Assert.True(ManagedServiceStartGate.IsBlockedForTests);
            Assert.Throws<InvalidOperationException>(() => ManagedServiceStartGate.Enter());
        }
        finally
        {
            releasePredicate.TrySetResult(true);
            await begin.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        }
    }

    [Fact]
    public async Task BeginGeneration_DrainsAdmissionAndFailureStaysClosedUntilRetry()
    {
        IDisposable admission = ManagedServiceStartGate.Enter();
        Task<Exception?> rejected = Task.Run(() =>
            Record.Exception(() => ManagedServiceStartGate.BeginGeneration(() => false, static () => { }))
        );

        Assert.True(SpinWait.SpinUntil(() => ManagedServiceStartGate.IsBlockedForTests, TimeSpan.FromSeconds(5)));
        Assert.False(rejected.IsCompleted);
        Assert.Throws<InvalidOperationException>(() => ManagedServiceStartGate.Enter());

        admission.Dispose();
        Assert.IsType<InvalidOperationException>(
            await rejected.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken)
        );
        Assert.True(ManagedServiceStartGate.IsBlockedForTests);

        ManagedServiceStartGate.BeginGeneration(() => true, static () => { });
        using IDisposable reopened = ManagedServiceStartGate.Enter();
        Assert.False(ManagedServiceStartGate.IsBlockedForTests);
    }

    [Fact]
    public void BeginGeneration_PredicateThrowStaysClosedUntilSuccessfulRetry()
    {
        var expected = new InvalidOperationException("predicate failed");

        InvalidOperationException failure = Assert.Throws<InvalidOperationException>(() =>
            ManagedServiceStartGate.BeginGeneration(() => throw expected, static () => { })
        );

        Assert.Same(expected, failure);
        Assert.True(ManagedServiceStartGate.IsBlockedForTests);
        Assert.Throws<InvalidOperationException>(() => ManagedServiceStartGate.Enter());

        ManagedServiceStartGate.BeginGeneration(() => true, static () => { });
        using IDisposable reopened = ManagedServiceStartGate.Enter();
        Assert.False(ManagedServiceStartGate.IsBlockedForTests);
    }

    [Fact]
    public void ResumeGeneration_ReopensClosedGateAndIsNoOpWhenNotClosing()
    {
        int calls = 0;
        ManagedServiceStartGate.ResumeGeneration(() => calls++);
        Assert.Equal(0, calls);
        Assert.False(ManagedServiceStartGate.IsActive);

        ManagedServiceStartGate.BeginGeneration(static () => true, static () => { });
        Assert.True(ManagedServiceStartGate.IsActive);

        ManagedServiceStartGate.ResumeGeneration(() => calls++);
        Assert.Equal(0, calls);
        Assert.True(ManagedServiceStartGate.IsActive);

        ManagedServiceStartGate.BlockAndWait();
        Assert.False(ManagedServiceStartGate.IsActive);
        Assert.True(ManagedServiceStartGate.IsBlockedForTests);
        Assert.Throws<InvalidOperationException>(() => ManagedServiceStartGate.Enter());

        ManagedServiceStartGate.ResumeGeneration(() => calls++);
        Assert.Equal(1, calls);
        Assert.True(ManagedServiceStartGate.IsActive);
        Assert.False(ManagedServiceStartGate.IsBlockedForTests);
        using IDisposable admission = ManagedServiceStartGate.Enter();
    }

    [Fact]
    public void ResumeGeneration_SubsystemThrowKeepsGateClosed()
    {
        var expected = new InvalidOperationException("resume failed");
        ManagedServiceStartGate.BeginGeneration(static () => true, static () => { });
        ManagedServiceStartGate.BlockAndWait();

        InvalidOperationException failure = Assert.Throws<InvalidOperationException>(() =>
            ManagedServiceStartGate.ResumeGeneration(() => throw expected)
        );

        Assert.Same(expected, failure);
        Assert.False(ManagedServiceStartGate.IsActive);
        Assert.True(ManagedServiceStartGate.IsBlockedForTests);
        Assert.Throws<InvalidOperationException>(() => ManagedServiceStartGate.Enter());
    }
}
