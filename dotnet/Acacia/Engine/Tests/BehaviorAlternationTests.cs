using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>
/// Exercises region alternation: an FSM state whose body is a BT with an <c>on: status</c>
/// transition; a BT <c>Run</c> leaf executing an FSM sub-region that reaches a terminal state; and
/// FSM-in-FSM nesting.
/// </summary>
public class BehaviorAlternationTests
{
    [Fact]
    public void FsmStateWithBtBody_OnSuccessTransitionFires_WhenBodyTreeSucceeds()
    {
        bool taskDone = false;
        var leaves = new LeafTable();
        leaves.Task("DoWork", () => taskDone ? LayerStatus.Success : LayerStatus.Running);

        var builder = new GraphBuilder();

        // Root FSM: Working --(body succeeds)--> Done.
        var root = builder.Fsm("Root", "Working", root: true);
        root.State("Working", body: "WorkTree");
        root.State("Done");
        root.Transition("Working", "Done", on: LayerStatus.Success);

        // Body BT ticks the DoWork task.
        builder.Bt("WorkTree").Root(Task("DoWork"));

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);

        runner.Tick(0.1f); // enter Working, body created
        Assert.Equal("Working", runner.CurrentState);

        runner.Tick(0.1f); // body Running, no transition
        Assert.Equal("Working", runner.CurrentState);

        taskDone = true;
        runner.Tick(0.1f); // body succeeds -> on:Success fires
        Assert.Equal("Done", runner.CurrentState);
    }

    [Fact]
    public void FsmStateWithBtBody_OnFailureTransitionFires_WhenBodyTreeFails()
    {
        bool fail = false;
        var leaves = new LeafTable();
        leaves.Task("TryWork", () => fail ? LayerStatus.Failure : LayerStatus.Running);

        var builder = new GraphBuilder();
        var root = builder.Fsm("Root", "Attempting", root: true);
        root.State("Attempting", body: "AttemptTree");
        root.State("Failed");
        root.Transition("Attempting", "Failed", on: LayerStatus.Failure);
        builder.Bt("AttemptTree").Root(Task("TryWork"));

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);
        runner.Tick(0.1f);
        Assert.Equal("Attempting", runner.CurrentState);

        fail = true;
        runner.Tick(0.1f);
        Assert.Equal("Failed", runner.CurrentState);
    }

    [Fact]
    public void BtRunLeaf_ExecutesFsmSubRegion_MapsTerminalStateToSuccess()
    {
        bool advance = false;
        var leaves = new LeafTable();
        leaves.Condition("Advance", () => advance);

        var builder = new GraphBuilder();

        // Root BT runs an FSM sub-region until it reports a terminal status.
        builder.Bt("Root", root: true).Root(Run("SubFsm"));

        // Sub-FSM: Active --(Advance)--> Finished, where Finished is terminal with Success.
        var sub = builder.Fsm("SubFsm", "Active");
        sub.State("Active");
        sub.State("Finished", terminal: LayerStatus.Success);
        sub.Transition("Active", "Finished", condition: "Advance");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);

        runner.Tick(0.1f); // sub enters Active (non-terminal -> Running)
        Assert.Equal(LayerStatus.Running, runner.Status);

        runner.Tick(0.1f); // still Active
        Assert.Equal(LayerStatus.Running, runner.Status);

        advance = true;
        runner.Tick(0.1f); // Active -> Finished (terminal Success) -> Run maps to Success
        Assert.Equal(LayerStatus.Success, runner.Status);
    }

    [Fact]
    public void BtRunLeaf_FsmSubRegionTerminalFailure_MapsToFailure()
    {
        bool die = false;
        var leaves = new LeafTable();
        leaves.Condition("Die", () => die);

        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Run("SubFsm"));
        var sub = builder.Fsm("SubFsm", "Alive");
        sub.State("Alive");
        sub.State("Dead", terminal: LayerStatus.Failure);
        sub.Transition("Alive", "Dead", condition: "Die");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);

        die = true;
        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Failure, runner.Status);
    }

    [Fact]
    public void NestedFsmInFsm_InnerStateChangeRaisesEventForInnerRegion()
    {
        bool innerGo = false;
        var leaves = new LeafTable();
        leaves.Condition("InnerGo", () => innerGo);

        var builder = new GraphBuilder();

        var outer = builder.Fsm("Outer", "Parent", root: true);
        outer.State("Parent", body: "Inner");

        var inner = builder.Fsm("Inner", "A");
        inner.State("A");
        inner.State("B");
        inner.Transition("A", "B", condition: "InnerGo");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        var innerChanges = new List<(string Region, string? From, string To)>();
        runner.OnStateChanged += (_, e) =>
        {
            if (e.Region == "Inner")
                innerChanges.Add((e.Region, e.FromState, e.ToState));
        };

        runner.Tick(0.1f); // outer enters Parent, inner enters A
        runner.Tick(0.1f); // inner still A

        innerGo = true;
        runner.Tick(0.1f); // inner A -> B

        Assert.Contains(("Inner", null, "A"), innerChanges);
        Assert.Contains(("Inner", "A", "B"), innerChanges);
    }

    [Fact]
    public void FsmBody_ExitingOuterState_AbortsBodyRunningLeaf()
    {
        bool leave = false;
        var aborted = new List<string>();
        var leaves = new LeafTable();
        leaves.Condition("Leave", () => leave);
        leaves.Task("BodyTask", () => LayerStatus.Running);

        var builder = new GraphBuilder();
        var root = builder.Fsm("Root", "Busy", root: true);
        root.State("Busy", body: "BusyTree");
        root.State("Idle");
        root.Transition("Busy", "Idle", condition: "Leave");
        builder.Bt("BusyTree").Root(Task("BodyTask"));

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.CollectAborts(aborted);

        runner.Tick(0.1f); // enter Busy, body task running
        runner.Tick(0.1f);
        Assert.Empty(aborted);

        leave = true;
        runner.Tick(0.1f); // Busy -> Idle, body torn down
        Assert.Equal("Idle", runner.CurrentState);
        Assert.Contains("BodyTask", aborted);
    }

    [Fact]
    public void ForceState_OnNestedRegion_ChangesInnerStateOnly()
    {
        var leaves = new LeafTable();

        var builder = new GraphBuilder();
        var outer = builder.Fsm("Outer", "Parent", root: true);
        outer.State("Parent", body: "Inner");

        var inner = builder.Fsm("Inner", "A");
        inner.State("A");
        inner.State("B");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);

        runner.ForceState("Inner", "B");
        var snapshot = runner.CaptureSnapshot();
        Assert.Contains("Inner:B", snapshot.ActivePath);
        Assert.Contains("Outer:Parent", snapshot.ActivePath);
    }

    private static ManagedBehaviorOracle HostedOracle(params BtNode[] runs)
    {
        var leaves = new LeafTable();
        leaves.Task("Work", () => LayerStatus.Running);

        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Parallel(ParallelPolicy.RequireAll, runs));
        var hosted = builder.Fsm("Hosted", "A");
        hosted.State("A", body: "WorkTree");
        hosted.State("B");
        builder.Bt("WorkTree").Root(Task("Work"));

        return new ManagedBehaviorOracle(builder.Build(), leaves);
    }

    [Fact]
    public void ForceState_ReachesARegionARunNodeHoldsOpen()
    {
        var runner = HostedOracle(Run("Hosted"));
        runner.Tick(0.1f);

        runner.ForceState("Hosted", "B");

        Assert.Equal(new[] { "Root:bt", "Hosted:B" }, runner.CaptureSnapshot().ActivePath);
    }

    [Fact]
    public void ForceState_RefusesARegionRunNodesHoldOpenTwice()
    {
        var runner = HostedOracle(Run("Hosted"), Run("Hosted"));
        runner.Tick(0.1f);

        var failure = Assert.Throws<ArgumentException>(() => runner.ForceState("Hosted", "B"));
        Assert.Contains("more than once", failure.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Snapshot_ReportsStatesOfRegionsUnderRun_ButNotTheirNodes()
    {
        var runner = HostedOracle(Run("Hosted"));
        runner.Tick(0.1f);

        var snapshot = runner.CaptureSnapshot();

        Assert.Equal(new[] { "Root:bt", "Hosted:A", "WorkTree:bt" }, snapshot.ActivePath);
        Assert.Equal(new[] { "0", "0/0" }, snapshot.NodeStatuses.Select(node => node.Path));
    }
}
