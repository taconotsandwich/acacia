using System.Collections.Generic;
using System.Linq;
using Acacia.Engine.Behavior;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Ports the v1 <c>StateMachineDebugTests</c> to the managed parity oracle's snapshot and
/// state-change event while retaining the production debug data models.
/// </summary>
public class BehaviorDebugTests
{
    [Fact]
    public void Capture_ReturnsCurrentStatePreviousStateAndActiveTimers()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "A", root: true);
        fsm.State("A");
        fsm.State("B");
        fsm.Transition("A", "B", delay: 1.0f, condition: "True");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);
        runner.Tick(0.1f);

        var snapshot = runner.CaptureSnapshot();
        Assert.Equal("A", snapshot.CurrentState);
        Assert.Null(snapshot.PreviousState);
        Assert.Single(snapshot.ActiveDelays);
        var timer = snapshot.ActiveDelays[0];
        Assert.Equal("A", timer.FromState);
        Assert.Equal("B", timer.ToState);
        Assert.True(timer.Elapsed > 0f);
        Assert.Equal(1.0f, timer.Delay);
    }

    [Fact]
    public void Capture_ExcludesTimersAtZero()
    {
        var leaves = new LeafTable();
        leaves.Condition("False", () => false);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "A", root: true);
        fsm.State("A");
        fsm.State("B");
        fsm.Transition("A", "B", delay: 1.0f, condition: "False");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);
        runner.Tick(0.1f);

        var snapshot = runner.CaptureSnapshot();
        Assert.Empty(snapshot.ActiveDelays);
    }

    [Fact]
    public void AttachHistoryRecorder_RecordsEntriesOnStateChange()
    {
        bool a2b = false;
        bool b2c = false;
        bool c2a = false;

        var leaves = new LeafTable();
        leaves.Condition("A2B", () => a2b);
        leaves.Condition("B2C", () => b2c);
        leaves.Condition("C2A", () => c2a);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "A", root: true);
        fsm.State("A");
        fsm.State("B");
        fsm.State("C");
        fsm.Transition("A", "B", condition: "A2B");
        fsm.Transition("B", "C", condition: "B2C");
        fsm.Transition("C", "A", condition: "C2A");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        var recorder = AttachHistoryRecorder(runner);
        runner.Tick(0.1f);

        a2b = true;
        runner.Tick(0.1f);
        a2b = false;
        b2c = true;
        runner.Tick(0.1f);
        b2c = false;
        c2a = true;
        runner.Tick(0.1f);

        // Filter out the initial entry record (FromState == null).
        var transitions = recorder.Records
            .Where(r => r.FromState is not null)
            .ToList();

        Assert.Equal(3, transitions.Count);
        Assert.Equal(("A", "B"), (transitions[0].FromState, transitions[0].ToState));
        Assert.Equal(("B", "C"), (transitions[1].FromState, transitions[1].ToState));
        Assert.Equal(("C", "A"), (transitions[2].FromState, transitions[2].ToState));
    }

    [Fact]
    public void AttachHistoryRecorder_RingBufferDropsOldest_WhenCapacityExceeded()
    {
        int target = 0;
        var states = new[] { "S0", "S1", "S2", "S3", "S4", "S5", "S6" };

        var leaves = new LeafTable();
        for (int i = 0; i < states.Length - 1; i++)
        {
            int captured = i + 1;
            leaves.Condition($"T{i}", () => target >= captured);
        }

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "S0", root: true);
        foreach (var s in states)
            fsm.State(s);
        for (int i = 0; i < states.Length - 1; i++)
            fsm.Transition(states[i], states[i + 1], condition: $"T{i}");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);

        var recorder = AttachHistoryRecorder(runner, capacity: 6);
        runner.Tick(0.1f);

        for (int i = 1; i <= 6; i++)
        {
            target = i;
            runner.Tick(0.1f);
        }

        // The full chain produces an initial-entry record plus six S(n)->S(n+1) transitions.
        // With capacity 6 the oldest record (the initial entry) is evicted, leaving the six
        // transitions in order.
        var records = recorder.Records;

        // 7 records are produced (initial entry + six transitions); capacity 6 evicts the oldest
        // (the initial null -> S0 entry), leaving the six transitions in declaration order.
        Assert.Equal(6, records.Count);
        Assert.Equal(("S0", "S1"), (records[0].FromState, records[0].ToState));
        Assert.Equal(("S1", "S2"), (records[1].FromState, records[1].ToState));
        Assert.Equal(("S2", "S3"), (records[2].FromState, records[2].ToState));
        Assert.Equal(("S3", "S4"), (records[3].FromState, records[3].ToState));
        Assert.Equal(("S4", "S5"), (records[4].FromState, records[4].ToState));
        Assert.Equal(("S5", "S6"), (records[5].FromState, records[5].ToState));
    }

    [Fact]
    public void Snapshot_ReportsActivePath()
    {
        var leaves = new LeafTable();
        var builder = new GraphBuilder();
        var fsm = builder.Fsm("Root", "Idle", root: true);
        fsm.State("Idle");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);

        var snapshot = runner.CaptureSnapshot();
        Assert.Contains("Root:Idle", snapshot.ActivePath);
    }

    private static BehaviorGraphHistoryRecorder AttachHistoryRecorder(
        ManagedBehaviorOracle runner,
        int capacity = 64)
    {
        var recorder = new BehaviorGraphHistoryRecorder(capacity);
        runner.OnStateChanged += (_, e) => recorder.Record(
            new BehaviorStateChangeRecord(
                e.Region,
                e.FromState,
                e.ToState,
                e.TransitionPriority,
                e.WasForced));
        return recorder;
    }
}
