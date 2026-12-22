using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>
/// Runs execution sequences through the oracle: activation identity, the exit contract, nested
/// teardown order, and the pause, stop, restart, replacement and root completion operations.
/// </summary>
public class BehaviorLifecycleTests
{
    private static ManagedBehaviorOracle BuildBt(LeafTable leaves, BtNode root)
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(root);
        return new ManagedBehaviorOracle(builder.Build(), leaves);
    }

    private static List<TaskExitEventArgs> CollectExits(ManagedBehaviorOracle runner)
    {
        var exits = new List<TaskExitEventArgs>();
        runner.OnTaskExit += (_, e) => exits.Add(e);
        return exits;
    }

    [Fact]
    public void ReenteringTheSameNode_GetsANewExecution()
    {
        var leaves = new LeafTable();
        var seen = new List<ExecutionId>();
        ManagedBehaviorOracle? runner = null;
        leaves.Task("Step", () =>
        {
            seen.Add(runner!.LeafExecution);
            return LayerStatus.Success;
        });
        runner = BuildBt(leaves, Task("Step"));
        var exits = CollectExits(runner);

        runner.Tick(0.1f);
        runner.Tick(0.1f);

        Assert.Equal(2, seen.Count);
        Assert.NotEqual(default(ExecutionId), seen[0]);
        Assert.NotEqual(seen[0], seen[1]);
        Assert.Equal(seen, exits.Select(e => e.Execution));
    }

    [Fact]
    public void RunningTask_KeepsItsExecutionUntilItEnds()
    {
        var leaves = new LeafTable();
        var seen = new List<ExecutionId>();
        var results = new Queue<LayerStatus>(new[] { LayerStatus.Running, LayerStatus.Running, LayerStatus.Failure });
        ManagedBehaviorOracle? runner = null;
        leaves.Task("Step", () =>
        {
            seen.Add(runner!.LeafExecution);
            return results.Dequeue();
        });
        runner = BuildBt(leaves, Task("Step"));
        var exits = CollectExits(runner);

        runner.Tick(0.1f);
        runner.Tick(0.1f);
        Assert.Empty(exits);
        runner.Tick(0.1f);

        Assert.Single(seen.Distinct());
        var exit = Assert.Single(exits);
        Assert.Equal(seen[0], exit.Execution);
        Assert.Equal(LayerStatus.Failure, exit.Status);
        Assert.Equal(ExitCause.Completed, exit.Cause);
    }

    [Fact]
    public void ImmediateSuccess_ExitsOnce_AndNeverAgainOnTeardown()
    {
        var leaves = new LeafTable();
        leaves.Task("Quick", () => LayerStatus.Success);
        leaves.Task("Hold", () => LayerStatus.Running);
        var runner = BuildBt(leaves, Sequence(Task("Quick"), Task("Hold")));
        var exits = CollectExits(runner);

        runner.Tick(0.1f);

        var quick = Assert.Single(exits);
        Assert.Equal("Quick", quick.Task);
        Assert.Equal(LayerStatus.Success, quick.Status);
        Assert.Equal(ExitCause.Completed, quick.Cause);

        runner.Reset();

        Assert.Equal(new[] { "Quick", "Hold" }, exits.Select(e => e.Task));
        Assert.Equal(LayerStatus.Running, exits[1].Status);
        Assert.Equal(ExitCause.Reset, exits[1].Cause);
    }

    [Fact]
    public void TaskThatNeverStarted_GetsNoExit()
    {
        var leaves = new LeafTable();
        leaves.Task("First", () => LayerStatus.Running);
        leaves.Task("Second", () => LayerStatus.Success);
        var runner = BuildBt(leaves, Sequence(Task("First"), Task("Second")));
        var exits = CollectExits(runner);

        runner.Tick(0.1f);
        runner.Stop();

        Assert.Equal("First", Assert.Single(exits).Task);
    }

    [Fact]
    public void NestedCancellation_TearsDownChildrenBeforeParents()
    {
        var order = new List<string>();
        var leaves = new LeafTable();
        leaves.Action("OuterExit", () => order.Add("exit:Outer"));
        leaves.Action("InnerExit", () => order.Add("exit:Inner"));
        leaves.Task("OuterTask", () => LayerStatus.Running);
        leaves.Task("InnerTask", () => LayerStatus.Running);

        var builder = new GraphBuilder();
        var outer = builder.Fsm("Outer", "Busy", root: true);
        outer.State("Busy", body: "Body", onExit: new[] { "OuterExit" });
        builder.Bt("Body").Root(Parallel(ParallelPolicy.RequireAll, Task("OuterTask"), Run("Inner")));
        var inner = builder.Fsm("Inner", "Working");
        inner.State("Working", body: "InnerBody", onExit: new[] { "InnerExit" });
        builder.Bt("InnerBody").Root(Task("InnerTask"));

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.OnTaskExit += (_, e) => order.Add($"task:{e.Task}:{e.Cause}");

        runner.Tick(0.1f); // enter Busy
        runner.Tick(0.1f); // start OuterTask, enter Working
        runner.Tick(0.1f); // start InnerTask
        Assert.Empty(order);

        runner.Stop();

        Assert.Equal(
            new[] { "task:OuterTask:Cancelled", "task:InnerTask:Cancelled", "exit:Inner", "exit:Outer" },
            order
        );
    }

    [Fact]
    public void Replacement_EndsTheActiveTaskWithItsOldRevision_BeforeTheNewGraphEnters()
    {
        var order = new List<string>();
        var leaves = new LeafTable();
        leaves.Task("OldTask", () => LayerStatus.Running);
        leaves.Action("OldExit", () => order.Add("exit:Old"));
        leaves.Action("NewEnter", () => order.Add("enter:New"));

        var oldGraph = new GraphBuilder();
        var oldFsm = oldGraph.Fsm("M", "Busy", root: true);
        oldFsm.State("Busy", body: "Body", onExit: new[] { "OldExit" });
        oldGraph.Bt("Body").Root(Task("OldTask"));

        var newGraph = new GraphBuilder();
        var newFsm = newGraph.Fsm("M", "Fresh", root: true);
        newFsm.State("Fresh", onEnter: new[] { "NewEnter" });

        var runner = new ManagedBehaviorOracle(oldGraph.Build(), leaves);
        var exits = CollectExits(runner);
        runner.OnTaskExit += (_, e) => order.Add($"task:{e.Task}:{e.Cause}");

        runner.Tick(0.1f);
        runner.Tick(0.1f);
        Assert.True(runner.SwapGraph(newGraph.Build()));
        runner.Tick(0.1f);

        Assert.Equal(new[] { "task:OldTask:Replaced", "exit:Old", "enter:New" }, order);
        Assert.Equal(1ul, Assert.Single(exits).GraphRevision);
    }

    [Fact]
    public void ThrowingExitCallback_DoesNotStopTheTeardown()
    {
        var leaves = new LeafTable();
        var stateExits = 0;
        leaves.Task("Left", () => LayerStatus.Running);
        leaves.Task("Right", () => LayerStatus.Running);
        leaves.Action("Exit", () => stateExits++);

        var builder = new GraphBuilder();
        var root = builder.Fsm("M", "Busy", root: true);
        root.State("Busy", body: "Body", onExit: new[] { "Exit" });
        builder.Bt("Body").Root(Parallel(ParallelPolicy.RequireAll, Task("Left"), Task("Right")));

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        var exits = new List<string>();
        runner.OnTaskExit += (_, e) =>
        {
            exits.Add(e.Task);
            if (e.Task == "Left")
            {
                throw new InvalidOperationException("exit callback failed");
            }
        };

        runner.Tick(0.1f);
        runner.Tick(0.1f);

        var failure = Assert.Throws<InvalidOperationException>(() => runner.Stop());

        Assert.Equal("exit callback failed", failure.Message);
        Assert.Equal(new[] { "Left", "Right" }, exits);
        Assert.Equal(1, stateExits);
        Assert.Equal(ExecutionPhase.Stopped, runner.Phase);
    }

    [Fact]
    public void ThrowingExitAction_RunsTheRemainingActions_AndSurfacesEveryFailure()
    {
        var leaves = new LeafTable();
        var ran = new List<string>();
        leaves.Action("BadOne", () =>
        {
            ran.Add("BadOne");
            throw new InvalidOperationException("one");
        });
        leaves.Action("BadTwo", () =>
        {
            ran.Add("BadTwo");
            throw new InvalidOperationException("two");
        });

        var builder = new GraphBuilder();
        var root = builder.Fsm("M", "Busy", root: true);
        root.State("Busy", onExit: new[] { "BadOne", "BadTwo" });

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);

        var failure = Assert.Throws<AggregateException>(() => runner.Reset());

        Assert.Equal(2, failure.InnerExceptions.Count);
        Assert.Equal(new[] { "BadOne", "BadTwo" }, ran);
        Assert.Equal(ExecutionPhase.Active, runner.Phase);
    }

    [Theory]
    [InlineData("force")]
    [InlineData("stop")]
    [InlineData("reset")]
    [InlineData("swap")]
    public void StateExit_RunsExactlyOnceOnEveryExitPath(string path)
    {
        var leaves = new LeafTable();
        var exits = 0;
        leaves.Action("Exit", () => exits++);

        var builder = new GraphBuilder();
        var root = builder.Fsm("M", "Busy", root: true);
        root.State("Busy", onExit: new[] { "Exit" });
        root.State("Idle");
        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);

        switch (path)
        {
            case "force":
                runner.ForceState("Idle");
                break;
            case "stop":
                runner.Stop();
                runner.Stop();
                break;
            case "reset":
                runner.Reset();
                break;
            case "swap":
                var next = new GraphBuilder();
                next.Fsm("M", "Other", root: true).State("Other");
                Assert.True(runner.SwapGraph(next.Build()));
                break;
        }

        Assert.Equal(1, exits);
    }

    [Fact]
    public void StateActivation_IsIdentifiedAcrossReentry()
    {
        var leaves = new LeafTable();
        var builder = new GraphBuilder();
        var root = builder.Fsm("M", "A", root: true);
        root.State("A");
        root.State("B");
        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        var entered = new List<ExecutionId>();
        runner.OnStateChanged += (_, e) => entered.Add(e.Execution);

        runner.Tick(0.1f);
        runner.ForceState("B");
        runner.ForceState("A");

        Assert.Equal(3, entered.Distinct().Count());
    }

    [Fact]
    public void Pause_FreezesTheSameExecution_AndResumeContinuesIt()
    {
        var leaves = new LeafTable();
        var seen = new List<ExecutionId>();
        ManagedBehaviorOracle? runner = null;
        leaves.Task("Hold", () =>
        {
            seen.Add(runner!.LeafExecution);
            return LayerStatus.Running;
        });
        runner = BuildBt(leaves, Task("Hold"));
        var exits = CollectExits(runner);

        runner.Tick(0.1f);
        runner.Pause();
        runner.Tick(0.1f);
        runner.Tick(0.1f);

        Assert.True(runner.IsPaused);
        Assert.Single(seen);

        runner.Resume();
        runner.Tick(0.1f);

        Assert.False(runner.IsPaused);
        Assert.Equal(2, seen.Count);
        Assert.Single(seen.Distinct());
        Assert.Empty(exits);
    }

    [Fact]
    public void Stop_EndsEveryTask_RejectsTicks_AndResetStartsNewIdentities()
    {
        var leaves = new LeafTable();
        var seen = new List<ExecutionId>();
        ManagedBehaviorOracle? runner = null;
        leaves.Task("Hold", () =>
        {
            seen.Add(runner!.LeafExecution);
            return LayerStatus.Running;
        });
        runner = BuildBt(leaves, Task("Hold"));
        var exits = CollectExits(runner);

        runner.Tick(0.1f);
        runner.Stop(ExitCause.Disabled);

        Assert.Equal(ExecutionPhase.Stopped, runner.Phase);
        Assert.Equal(ExitCause.Disabled, Assert.Single(exits).Cause);
        Assert.Throws<InvalidOperationException>(() => runner.Tick(0.1f));
        Assert.Throws<InvalidOperationException>(() => runner.ForceState("Root", "Missing"));

        runner.Stop();
        Assert.Single(exits);

        runner.Reset();
        runner.Tick(0.1f);

        Assert.Equal(ExecutionPhase.Active, runner.Phase);
        Assert.Equal(2, seen.Distinct().Count());
    }

    [Theory]
    [InlineData(ExitCause.Completed)]
    [InlineData(ExitCause.Preempted)]
    [InlineData(ExitCause.Reset)]
    [InlineData(ExitCause.Replaced)]
    [InlineData(ExitCause.OwnerLost)]
    public void Stop_RejectsCausesOtherOperationsOwn(ExitCause cause)
    {
        var leaves = new LeafTable();
        leaves.Task("Hold", () => LayerStatus.Running);
        var runner = BuildBt(leaves, Task("Hold"));

        Assert.Throws<ArgumentOutOfRangeException>(() => runner.Stop(cause));
    }

    [Fact]
    public void RootRepeat_EvaluatesAgain_AndFinish_EndsTheExecution()
    {
        var calls = 0;
        var leaves = new LeafTable();
        leaves.Task("Once", () =>
        {
            calls++;
            return LayerStatus.Success;
        });

        var repeat = BuildBt(leaves, Task("Once"));
        repeat.Tick(0.1f);
        repeat.Tick(0.1f);
        Assert.Equal(2, calls);
        Assert.Equal(ExecutionPhase.Active, repeat.Phase);

        calls = 0;
        var builder = new GraphBuilder { RootCompletion = RootCompletion.Finish };
        builder.Bt("Root", root: true).Root(Task("Once"));
        var finish = new ManagedBehaviorOracle(builder.Build(), leaves);
        var exits = CollectExits(finish);

        finish.Tick(0.1f);
        finish.Tick(0.1f);

        Assert.Equal(1, calls);
        Assert.Single(exits);
        Assert.Equal(ExecutionPhase.Finished, finish.Phase);
        Assert.Equal(LayerStatus.Success, finish.Status);

        finish.Reset();
        finish.Tick(0.1f);
        Assert.Equal(2, calls);
    }

    [Fact]
    public void RootFinish_ExitsTheTerminalStateOnce()
    {
        var leaves = new LeafTable();
        var stateExits = 0;
        leaves.Action("Exit", () => stateExits++);
        leaves.Task("Hold", () => LayerStatus.Running);
        leaves.Condition("Go", () => true);

        var builder = new GraphBuilder { RootCompletion = RootCompletion.Finish };
        var root = builder.Fsm("M", "Busy", root: true);
        root.State("Busy", body: "Body");
        root.State("Done", onExit: new[] { "Exit" }, terminal: LayerStatus.Success);
        root.Transition("Busy", "Done", condition: "Go");
        builder.Bt("Body").Root(Task("Hold"));
        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        var exits = CollectExits(runner);

        runner.Tick(0.1f);
        runner.Tick(0.1f);

        Assert.Equal(ExecutionPhase.Finished, runner.Phase);
        Assert.Equal(1, stateExits);
        Assert.Equal(ExitCause.Preempted, Assert.Single(exits).Cause);

        runner.Tick(0.1f);
        Assert.Equal(1, stateExits);
    }

    [Fact]
    public void RootCompletion_SurvivesTheRuntimeBlob_AndUnknownValuesAreRejected()
    {
        var builder = new GraphBuilder { RootCompletion = RootCompletion.Finish };
        builder.Fsm("M", "A", root: true).State("A");
        var asset = new BehaviorGraphAsset(builder.Build());

        var bytes = asset.ToRuntimeBytes();
        Assert.Equal(RootCompletion.Finish, BehaviorGraphAsset.FromRuntimeBytes(bytes).Descriptor!.RootCompletion);

        bytes[6] = 0xFF;
        Assert.Throws<System.IO.InvalidDataException>(() => BehaviorGraphAsset.FromRuntimeBytes(bytes));
    }
}
