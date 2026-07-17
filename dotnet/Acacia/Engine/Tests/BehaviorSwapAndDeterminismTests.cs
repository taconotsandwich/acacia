using System.Collections.Generic;
using Acacia.Engine.Behavior;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>
/// Covers <see cref="ManagedBehaviorOracle.SwapGraph"/> behavior (reset, preserveState, invalid swap
/// rejection) and end-to-end determinism replay.
/// </summary>
public class BehaviorSwapAndDeterminismTests
{
    private static (BehaviorGraphDescriptor Descriptor, LeafTable Leaves) BuildTwoStateGraph(
        out System.Func<bool> trigger)
    {
        bool go = false;
        trigger = () => go;
        var localTrigger = trigger;

        var leaves = new LeafTable();
        leaves.Condition("Go", localTrigger);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "Idle", root: true);
        fsm.State("Idle");
        fsm.State("Active");
        fsm.Transition("Idle", "Active", condition: "Go");

        return (builder.Build(), leaves);
    }

    [Fact]
    public void SwapGraph_ResetsToNewGraphInitialState()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);

        var b1 = new GraphBuilder();
        var f1 = b1.Fsm("M", "Idle", root: true);
        f1.State("Idle");
        f1.State("Running");
        f1.Transition("Idle", "Running", condition: "True");
        var runner = new ManagedBehaviorOracle(b1.Build(), leaves);

        runner.Tick(0.1f);
        runner.Tick(0.1f);
        Assert.Equal("Running", runner.CurrentState);

        var b2 = new GraphBuilder();
        var f2 = b2.Fsm("M", "Start", root: true);
        f2.State("Start");
        f2.State("End");
        f2.Transition("Start", "End", condition: "True");

        Assert.True(runner.SwapGraph(b2.Build()));
        // After swap (before any tick) the new graph is uninitialized; first tick enters Start.
        runner.Tick(0.1f);
        Assert.Equal("Start", runner.CurrentState);
    }

    [Fact]
    public void SwapGraph_PreserveState_ReEntersSameNamedState()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);

        var b1 = new GraphBuilder();
        var f1 = b1.Fsm("M", "Idle", root: true);
        f1.State("Idle");
        f1.State("Combat");
        f1.Transition("Idle", "Combat", condition: "True");
        var runner = new ManagedBehaviorOracle(b1.Build(), leaves);

        runner.Tick(0.1f);
        runner.Tick(0.1f);
        Assert.Equal("Combat", runner.CurrentState);

        // New graph also defines Combat; preserveState should re-enter it.
        var b2 = new GraphBuilder();
        var f2 = b2.Fsm("M", "Idle", root: true);
        f2.State("Idle");
        f2.State("Combat");
        f2.State("Flee");
        f2.Transition("Combat", "Flee", condition: "True");

        Assert.True(runner.SwapGraph(b2.Build(), preserveState: true));
        Assert.Equal("Combat", runner.CurrentState);
    }

    [Fact]
    public void SwapGraph_PreserveState_FallsBackToInitialWhenStateAbsent()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);

        var b1 = new GraphBuilder();
        var f1 = b1.Fsm("M", "Idle", root: true);
        f1.State("Idle");
        f1.State("Combat");
        f1.Transition("Idle", "Combat", condition: "True");
        var runner = new ManagedBehaviorOracle(b1.Build(), leaves);

        runner.Tick(0.1f);
        runner.Tick(0.1f);
        Assert.Equal("Combat", runner.CurrentState);

        // New graph has no "Combat" state; preserveState cannot re-enter, so it stays uninitialized
        // and the first tick enters the new initial state.
        var b2 = new GraphBuilder();
        var f2 = b2.Fsm("M", "Spawn", root: true);
        f2.State("Spawn");
        f2.State("Wander");

        Assert.True(runner.SwapGraph(b2.Build(), preserveState: true));
        runner.Tick(0.1f);
        Assert.Equal("Spawn", runner.CurrentState);
    }

    [Fact]
    public void SwapGraph_IncompatibleLeafNames_ThrowsAndKeepsOldGraph()
    {
        var leaves = new LeafTable();
        leaves.Condition("Known", () => true);

        var b1 = new GraphBuilder();
        var f1 = b1.Fsm("M", "Idle", root: true);
        f1.State("Idle");
        f1.State("Active");
        f1.Transition("Idle", "Active", condition: "Known");
        var runner = new ManagedBehaviorOracle(b1.Build(), leaves);

        runner.Tick(0.1f);
        Assert.Equal("Idle", runner.CurrentState);

        // New graph references a condition the table does not contain.
        var b2 = new GraphBuilder();
        var f2 = b2.Fsm("M", "Idle", root: true);
        f2.State("Idle");
        f2.State("Active");
        f2.Transition("Idle", "Active", condition: "Unknown");

        Assert.Throws<System.ArgumentException>(() => runner.SwapGraph(b2.Build()));

        // Old graph still runs: forcing the old "Active" state still works.
        runner.ForceState("Active");
        Assert.Equal("Active", runner.CurrentState);
    }

    [Fact]
    public void SwapGraph_AbortsRunningLeavesOfOldGraph()
    {
        var leaves = new LeafTable();
        var aborted = new List<string>();
        leaves.Task("OldRunner", () => LayerStatus.Running);
        leaves.Condition("True", () => true);

        var b1 = new GraphBuilder();
        b1.Bt("Root", root: true).Root(Task("OldRunner"));
        var runner = new ManagedBehaviorOracle(b1.Build(), leaves);
        runner.OnLeafAbort += aborted.Add;

        runner.Tick(0.1f);
        Assert.Equal(LayerStatus.Running, runner.Status);

        var b2 = new GraphBuilder();
        var f2 = b2.Fsm("M", "Idle", root: true);
        f2.State("Idle");

        Assert.True(runner.SwapGraph(b2.Build()));
        Assert.Contains("OldRunner", aborted);
    }

    [Fact]
    public void Reset_ReturnsToInitialState()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);

        var b = new GraphBuilder();
        var f = b.Fsm("M", "Idle", root: true);
        f.State("Idle");
        f.State("Running");
        f.Transition("Idle", "Running", condition: "True");
        var runner = new ManagedBehaviorOracle(b.Build(), leaves);

        runner.Tick(0.1f);
        runner.Tick(0.1f);
        Assert.Equal("Running", runner.CurrentState);

        runner.Reset();
        runner.Tick(0.1f);
        Assert.Equal("Idle", runner.CurrentState);
    }

    [Fact]
    public void DeterminismReplay_IdenticalStateSequenceAcrossTwoRuns()
    {
        string[] Run()
        {
            int counter = 0;
            var leaves = new LeafTable();
            leaves.Condition("Even", () => counter % 2 == 0);
            leaves.Condition("Odd", () => counter % 2 == 1);

            var b = new GraphBuilder();
            var f = b.Fsm("M", "A", root: true);
            f.State("A");
            f.State("B");
            f.Transition("A", "B", delay: 0.2f, condition: "Even");
            f.Transition("B", "A", condition: "Odd");

            var runner = new ManagedBehaviorOracle(b.Build(), leaves);
            runner.Tick(0.1f);

            var log = new List<string>();
            for (int i = 0; i < 40; i++)
            {
                counter = i;
                runner.Tick(0.1f);
                log.Add(runner.CurrentState!);
            }

            return log.ToArray();
        }

        Assert.Equal(Run(), Run());
    }

    [Fact]
    public void DeterminismReplay_BehaviorTreeWithTimers_IdenticalAcrossRuns()
    {
        string[] Run()
        {
            var leaves = new LeafTable();
            leaves.Condition("True", () => true);

            var b = new GraphBuilder();
            b.Bt("Root", root: true).Root(
                Repeat(
                    Sequence(Wait(0.3f), Condition("True")),
                    count: -1));

            var runner = new ManagedBehaviorOracle(b.Build(), leaves);

            var log = new List<string>();
            for (int i = 0; i < 30; i++)
            {
                runner.Tick(0.1f);
                log.Add(runner.Status.ToString());
            }

            return log.ToArray();
        }

        Assert.Equal(Run(), Run());
    }
}
