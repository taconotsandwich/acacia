using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>
/// Exercises behavior-tree region semantics: composites (Sequence/Selector/Parallel), every
/// decorator (Invert/Repeat/Cooldown/Timeout/Guard), the Wait/Task/Condition leaves, reactive guard
/// abort (OnTaskExit), and the LeafJustEntered stateful-leaf hook.
/// </summary>
public class BehaviorTreeTests
{
    private static ManagedBehaviorOracle BuildBt(LeafTable leaves, BtNode root)
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(root);
        return new ManagedBehaviorOracle(builder.Build(), leaves);
    }

    // ---- Sequence --------------------------------------------------------

    [Fact]
    public void Sequence_AllChildrenSucceed_ReturnsSuccess()
    {
        var leaves = new LeafTable();
        leaves.Condition("T", () => true);
        var runner = BuildBt(leaves, Sequence(Condition("T"), Condition("T")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
    }

    [Fact]
    public void Sequence_FirstChildFails_ReturnsFailureFast()
    {
        var leaves = new LeafTable();
        int secondEvaluated = 0;
        leaves.Condition("False", () => false);
        leaves.Condition("CountAndFail", () =>
        {
            secondEvaluated++;
            return false;
        });
        var runner = BuildBt(leaves, Sequence(Condition("False"), Condition("CountAndFail")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Failure, runner.Status);
        Assert.Equal(0, secondEvaluated);
    }

    [Fact]
    public void Sequence_RunningChild_ReturnsRunning_ThenAdvances()
    {
        var leaves = new LeafTable();
        int firstCalls = 0;
        leaves.Task("FirstRunsThenSucceeds", () =>
        {
            firstCalls++;
            return firstCalls >= 2 ? LayerStatus.Success : LayerStatus.Running;
        });
        leaves.Condition("True", () => true);
        var runner = BuildBt(leaves, Sequence(Task("FirstRunsThenSucceeds"), Condition("True")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
    }

    // ---- Selector --------------------------------------------------------

    [Fact]
    public void Selector_FirstChildSucceeds_ReturnsSuccessFast()
    {
        var leaves = new LeafTable();
        int secondEvaluated = 0;
        leaves.Condition("True", () => true);
        leaves.Condition("CountAndSucceed", () =>
        {
            secondEvaluated++;
            return true;
        });
        var runner = BuildBt(leaves, Selector(Condition("True"), Condition("CountAndSucceed")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
        Assert.Equal(0, secondEvaluated);
    }

    [Fact]
    public void Selector_AllChildrenFail_ReturnsFailure()
    {
        var leaves = new LeafTable();
        leaves.Condition("False", () => false);
        var runner = BuildBt(leaves, Selector(Condition("False"), Condition("False")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Failure, runner.Status);
    }

    // ---- Parallel --------------------------------------------------------

    [Fact]
    public void Parallel_RequireOne_SucceedsWhenAnyChildSucceeds()
    {
        var leaves = new LeafTable();
        leaves.Task("Running", () => LayerStatus.Running);
        leaves.Condition("True", () => true);
        var runner = BuildBt(leaves, Parallel(ParallelPolicy.RequireOne, Task("Running"), Condition("True")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
    }

    [Fact]
    public void Parallel_RequireOne_FailsOnlyWhenAllFail()
    {
        var leaves = new LeafTable();
        leaves.Condition("False", () => false);
        var runner = BuildBt(leaves, Parallel(ParallelPolicy.RequireOne, Condition("False"), Condition("False")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Failure, runner.Status);
    }

    [Fact]
    public void Parallel_RequireAll_FailsWhenAnyChildFails()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);
        leaves.Condition("False", () => false);
        var runner = BuildBt(leaves, Parallel(ParallelPolicy.RequireAll, Condition("True"), Condition("False")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Failure, runner.Status);
    }

    [Fact]
    public void Parallel_RequireAll_SucceedsWhenAllSucceed()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);
        var runner = BuildBt(leaves, Parallel(ParallelPolicy.RequireAll, Condition("True"), Condition("True")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
    }

    [Fact]
    public void Parallel_AbortsRunningChildrenWhenResolved_OnTaskExitFires()
    {
        var leaves = new LeafTable();
        var aborted = new List<string>();
        leaves.Task("LongRunner", () => LayerStatus.Running);
        leaves.Condition("True", () => true);
        var runner = BuildBt(leaves, Parallel(ParallelPolicy.RequireOne, Task("LongRunner"), Condition("True")));
        runner.CollectAborts(aborted);

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
        Assert.Contains("LongRunner", aborted);
    }

    // ---- Invert ----------------------------------------------------------

    [Fact]
    public void Invert_SwapsSuccessAndFailure()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);
        leaves.Condition("False", () => false);

        var s = BuildBt(leaves, Invert(Condition("True")));
        s.Tick(0.1f);
        Assert.Equal(LayerStatus.Failure, s.Status);

        var f = BuildBt(leaves, Invert(Condition("False")));
        f.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, f.Status);
    }

    [Fact]
    public void Invert_RunningPassesThrough()
    {
        var leaves = new LeafTable();
        leaves.Task("Running", () => LayerStatus.Running);
        var runner = BuildBt(leaves, Invert(Task("Running")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);
    }

    // ---- Repeat ----------------------------------------------------------

    [Fact]
    public void Repeat_ReRunsChildUpToCount_ThenSucceeds()
    {
        var leaves = new LeafTable();
        int runs = 0;
        leaves.Condition("CountSucceed", () =>
        {
            runs++;
            return true;
        });
        var runner = BuildBt(leaves, Repeat(Condition("CountSucceed"), count: 3));

        // Each completion is followed by a Running report; the 3rd completion yields Success.
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
        Assert.Equal(3, runs);
    }

    [Fact]
    public void Repeat_Forever_NeverReportsSuccess()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);
        var runner = BuildBt(leaves, Repeat(Condition("True"), count: -1));

        for (int i = 0; i < 20; i++)
        {
            runner.Tick(0.1f);
            Assert.Equal(LayerStatus.Running, runner.Status);
        }
    }

    // ---- Cooldown --------------------------------------------------------

    [Fact]
    public void Cooldown_BlocksReentryUntilElapsed()
    {
        var leaves = new LeafTable();
        int runs = 0;
        leaves.Condition("CountSucceed", () =>
        {
            runs++;
            return true;
        });
        var runner = BuildBt(leaves, Cooldown(0.5f, Condition("CountSucceed")));

        // First tick: child runs and succeeds, cooldown primes.
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
        Assert.Equal(1, runs);

        // Within cooldown window: Failure, child not re-run.
        for (int i = 0; i < 4; i++)
        {
            runner.Tick(0.1f);
            Assert.Equal(LayerStatus.Failure, runner.Status);
        }

        Assert.Equal(1, runs);

        // After 0.5s elapsed (tick 6 total => 0.5s since completion): child runs again.
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
        Assert.Equal(2, runs);
    }

    // ---- Timeout ---------------------------------------------------------

    [Fact]
    public void Timeout_FailsWhenChildExceedsBudget_AbortsChild()
    {
        var leaves = new LeafTable();
        var aborted = new List<string>();
        leaves.Task("Forever", () => LayerStatus.Running);
        var runner = BuildBt(leaves, Timeout(0.3f, Task("Forever")));
        runner.CollectAborts(aborted);

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);
        // Total elapsed now 0.4 > 0.3 -> Failure on the next tick, child aborted.
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Failure, runner.Status);
        Assert.Contains("Forever", aborted);
    }

    [Fact]
    public void Timeout_ChildSucceedsWithinBudget_ReturnsSuccess()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);
        var runner = BuildBt(leaves, Timeout(1.0f, Condition("True")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
    }

    // ---- Guard -----------------------------------------------------------

    [Fact]
    public void Guard_ConditionTrue_TicksChild()
    {
        var leaves = new LeafTable();
        leaves.Condition("Allow", () => true);
        leaves.Condition("ChildOk", () => true);
        var runner = BuildBt(leaves, Guard("Allow", Condition("ChildOk")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
    }

    [Fact]
    public void Guard_ConditionFalse_ReturnsFailure()
    {
        var leaves = new LeafTable();
        leaves.Condition("Block", () => false);
        leaves.Condition("ChildOk", () => true);
        var runner = BuildBt(leaves, Guard("Block", Condition("ChildOk")));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Failure, runner.Status);
    }

    [Fact]
    public void Guard_ReactiveAbort_TearsDownRunningChild_OnTaskExitFires()
    {
        bool allow = true;
        var aborted = new List<string>();
        var leaves = new LeafTable();
        leaves.Condition("Allow", () => allow);
        leaves.Task("LongTask", () => LayerStatus.Running);
        var runner = BuildBt(leaves, Guard("Allow", Task("LongTask"), abort: AbortPolicy.SelfOnly));
        runner.CollectAborts(aborted);

        // Child starts running while the guard allows.
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);
        Assert.Empty(aborted);

        // Guard flips false: child is aborted, guard reports Failure.
        allow = false;
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Failure, runner.Status);
        Assert.Contains("LongTask", aborted);
    }

    [Fact]
    public void Guard_AbortNone_DoesNotEndTheRunningTask()
    {
        bool allow = true;
        var aborted = new List<string>();
        var leaves = new LeafTable();
        leaves.Condition("Allow", () => allow);
        leaves.Task("LongTask", () => LayerStatus.Running);
        var runner = BuildBt(leaves, Guard("Allow", Task("LongTask"), abort: AbortPolicy.None));
        runner.CollectAborts(aborted);

        runner.Tick(0.1f);
        allow = false;
        runner.Tick(0.1f);

        Assert.Equal(LayerStatus.Failure, runner.Status);
        Assert.Empty(aborted);
    }

    [Fact]
    public void Guard_LowerPriority_AbortsRunningLowerPrioritySibling()
    {
        bool highPriorityReady = false;
        int highTaskTicks = 0;
        var aborted = new List<string>();
        var leaves = new LeafTable();
        leaves.Condition("HighPriorityReady", () => highPriorityReady);
        leaves.Task("HighTask", () =>
        {
            highTaskTicks++;
            return LayerStatus.Success;
        });
        leaves.Task("LowTask", () => LayerStatus.Running);
        var runner = BuildBt(
            leaves,
            Selector(Guard("HighPriorityReady", Task("HighTask"), abort: AbortPolicy.LowerPriority), Task("LowTask"))
        );
        runner.CollectAborts(aborted);

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);

        highPriorityReady = true;
        runner.Tick(0.1f);

        Assert.Equal(LayerStatus.Success, runner.Status);
        Assert.Equal(1, highTaskTicks);
        Assert.Contains("LowTask", aborted);
    }

    // ---- Wait ------------------------------------------------------------

    [Fact]
    public void Wait_SucceedsAfterConfiguredSeconds()
    {
        var leaves = new LeafTable();
        var runner = BuildBt(leaves, Wait(0.3f));

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Success, runner.Status);
    }

    // ---- LeafJustEntered -------------------------------------------------

    [Fact]
    public void LeafJustEntered_TrueOnFirstTick_FalseAfterward()
    {
        var leaves = new LeafTable();
        var entrancePerTick = new List<bool>();
        ManagedBehaviorOracle? capture = null;
        leaves.Task("Tracked", () =>
        {
            entrancePerTick.Add(capture!.LeafJustEntered);
            return entrancePerTick.Count >= 3 ? LayerStatus.Success : LayerStatus.Running;
        });
        var runner = BuildBt(leaves, Task("Tracked"));
        capture = runner;

        runner.Tick(0.1f);
        runner.Tick(0.1f);
        runner.Tick(0.1f);

        Assert.Equal(new[] { true, false, false }, entrancePerTick);
    }

    [Fact]
    public void LeafJustEntered_ResetsAfterCompletion_TrueAgainOnReEntry()
    {
        var leaves = new LeafTable();
        var entrances = new List<bool>();
        ManagedBehaviorOracle? capture = null;
        leaves.Task("OneShot", () =>
        {
            entrances.Add(capture!.LeafJustEntered);
            return LayerStatus.Success;
        });
        // Repeat re-enters the task each cycle; each entry should report JustEntered == true.
        var runner = BuildBt(leaves, Repeat(Task("OneShot"), count: -1));
        capture = runner;

        runner.Tick(0.1f);
        runner.Tick(0.1f);
        runner.Tick(0.1f);

        Assert.All(entrances, e => Assert.True(e));
        Assert.Equal(3, entrances.Count);
    }

    // ---- Reset -----------------------------------------------------------

    [Fact]
    public void Reset_AbortsRunningLeaf_OnTaskExitFires()
    {
        var leaves = new LeafTable();
        var aborted = new List<string>();
        leaves.Task("Runner", () => LayerStatus.Running);
        var runner = BuildBt(leaves, Task("Runner"));
        runner.CollectAborts(aborted);

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);

        runner.Reset();
        Assert.Contains("Runner", aborted);
    }

    // ---- Validation ------------------------------------------------------

    [Fact]
    public void Constructor_UnknownTaskName_Throws()
    {
        var leaves = new LeafTable();
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Task("Missing"));

        var ex = Assert.Throws<System.ArgumentException>(() => new ManagedBehaviorOracle(builder.Build(), leaves));
        Assert.Contains("Missing", ex.Message);
    }

    [Fact]
    public void Constructor_UnknownRunRegion_Throws()
    {
        var leaves = new LeafTable();
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Run("Ghost"));

        var ex = Assert.Throws<System.ArgumentException>(() => new ManagedBehaviorOracle(builder.Build(), leaves));
        Assert.Contains("Ghost", ex.Message);
    }
}
