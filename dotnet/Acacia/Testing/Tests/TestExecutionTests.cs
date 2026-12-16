using Xunit;

namespace Acacia.Testing.Tests;

[Collection("Engine event loop")]
public sealed class TestExecutionTests
{
    [Fact]
    public void AssertionAfterSuspensionAndTeardownFailureAreBothRetained()
    {
        var resumed = new TaskCompletionSource();
        var definition = Definition(() =>
            new TestInvocation(
                async _ =>
                {
                    await resumed.Task;
                    Expect.Equal(42, 41);
                },
                [],
                [_ => throw new InvalidOperationException("teardown failed")]
            )
        );
        var execution = new TestExecution(definition, Context());
        execution.Start();
        Assert.Equal("running", execution.Status);
        resumed.SetResult();
        Assert.Equal("failed", execution.Status);
        Assert.Collection(
            execution.Failures,
            failure =>
            {
                Assert.Equal("assertion", failure.Kind);
                Assert.Equal("42", failure.Expected);
                Assert.Equal("41", failure.Actual);
                Assert.EndsWith("TestExecutionTests.cs", failure.SourceFile);
                Assert.True(failure.SourceLine > 0);
            },
            failure => Assert.Equal("teardown", failure.Kind)
        );
    }

    [Fact]
    public void FailedSetupStillRunsTeardownWithoutEnteringBody()
    {
        var calls = new List<string>();
        var execution = new TestExecution(
            Definition(() =>
                new TestInvocation(
                    _ =>
                    {
                        calls.Add("body");
                        return Task.CompletedTask;
                    },
                    [_ => throw new InvalidOperationException("setup failed")],
                    [
                        _ =>
                        {
                            calls.Add("teardown");
                            return Task.CompletedTask;
                        },
                    ]
                )
            ),
            Context()
        );
        execution.Start();
        Assert.Equal("failed", execution.Status);
        Assert.Equal(["teardown"], calls);
        Assert.Equal("setup", Assert.Single(execution.Failures).Kind);
    }

    [Fact]
    public void CancellationTerminatesAnUnresolvedTask()
    {
        var suspended = new TaskCompletionSource();
        var execution = new TestExecution(Definition(() => new TestInvocation(_ => suspended.Task, [], [])), Context());
        execution.Start();
        execution.Cancel();
        Assert.False(suspended.Task.IsCompleted);
        Assert.Equal("canceled", execution.Status);
    }

    [Fact]
    public void FrameWaitResumesThroughTheProductionContinuationScheduler()
    {
        Type scheduler = typeof(Engine.Acacia).Assembly.GetType("Acacia.Engine.ContinuationScheduler")!;
        var tick = scheduler
            .GetMethod("Tick", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!
            .CreateDelegate<Action>();
        var clear = scheduler
            .GetMethod("Clear", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!
            .CreateDelegate<Action>();
        clear();
        try
        {
            var execution = new TestExecution(
                Definition(() =>
                    new TestInvocation(
                        async context =>
                        {
                            await context.Wait.Frames(2);
                            Expect.IsTrue(false, "Assertion after two engine frames.");
                        },
                        [],
                        []
                    )
                ),
                Context()
            );
            execution.Start();
            tick();
            Assert.Equal("running", execution.Status);
            tick();
            Assert.Equal("failed", execution.Status);
            Assert.Equal("Assertion after two engine frames.", Assert.Single(execution.Failures).Message);
        }
        finally
        {
            clear();
        }
    }

    [Fact]
    public void EachCaseExecutionConstructsAFreshFixture()
    {
        int instanceCount = 0;
        var definition = Definition(() =>
        {
            instanceCount++;
            int count = 0;
            return new TestInvocation(
                _ =>
                {
                    Expect.Equal(1, ++count);
                    return Task.CompletedTask;
                },
                [],
                []
            );
        });
        var first = new TestExecution(definition, Context());
        var second = new TestExecution(definition, Context());
        first.Start();
        second.Start();
        Assert.Equal("passed", first.Status);
        Assert.Equal("passed", second.Status);
        Assert.Equal(2, instanceCount);
    }

    [Fact]
    public void CancellationRunsAsynchronousTeardownWithoutWaitingForTheAbandonedBody()
    {
        Type scheduler = typeof(Engine.Acacia).Assembly.GetType("Acacia.Engine.ContinuationScheduler")!;
        var tick = scheduler
            .GetMethod("Tick", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!
            .CreateDelegate<Action>();
        var clear = scheduler
            .GetMethod("Clear", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!
            .CreateDelegate<Action>();
        using var cancellation = new CancellationTokenSource();
        int teardownCount = 0;
        var context = new TestContext(_ => throw new InvalidOperationException(), () => (0UL, 0UL), cancellation.Token);
        clear();
        try
        {
            var execution = new TestExecution(
                Definition(() =>
                    new TestInvocation(
                        async test => await test.Wait.Frames(5),
                        [],
                        [
                            async test =>
                            {
                                await test.Wait.Frames(1);
                                teardownCount++;
                            },
                        ]
                    )
                ),
                context
            );
            execution.Start();
            cancellation.Cancel();
            execution.Cancel();
            Assert.Equal("running", execution.Status);
            tick();
            Assert.Equal("canceled", execution.Status);
            execution.Cancel();
            Assert.Equal(1, teardownCount);
        }
        finally
        {
            clear();
        }
    }

    [Fact]
    public void CancellationStopsTokenlessBodyAwaitersWhileTeardownAdvancesFrames()
    {
        Type scheduler = typeof(Engine.Acacia).Assembly.GetType("Acacia.Engine.ContinuationScheduler")!;
        var tick = scheduler
            .GetMethod("Tick", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!
            .CreateDelegate<Action>();
        var clear = scheduler
            .GetMethod("Clear", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!
            .CreateDelegate<Action>();
        int bodyMutations = 0;
        int teardownCount = 0;
        clear();
        try
        {
            var execution = new TestExecution(
                Definition(() =>
                    new TestInvocation(
                        async _ =>
                        {
                            await Engine.Acacia.NextFrame();
                            await Engine.Acacia.NextFrame();
                            bodyMutations++;
                        },
                        [],
                        [
                            async test =>
                            {
                                await test.Wait.Frames(2);
                                teardownCount++;
                            },
                        ]
                    )
                ),
                Context()
            );
            execution.Start();
            tick();
            execution.Cancel();
            tick();
            tick();
            Assert.Equal("canceled", execution.Status);
            Assert.Equal(0, bodyMutations);
            Assert.Equal(1, teardownCount);
        }
        finally
        {
            clear();
        }
    }

    internal static TestContext Context() =>
        new(_ => throw new InvalidOperationException("No fixture node requested."), () => (3UL, 2UL));

    internal static TestCaseDefinition Definition(Func<TestInvocation> create) =>
        new(new TestDescriptor("case", "case", "tests/Case.cs", 1, new TestOptions(), [], []), create);
}
