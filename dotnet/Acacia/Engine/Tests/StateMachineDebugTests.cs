using System;
using System.Collections.Generic;
using System.Linq;
using Acacia.Engine.Gameplay;
using Xunit;

namespace Acacia.Engine.Tests;

public class StateMachineDebugTests
{
    private sealed class TestMachine : StateMachineBase
    {
        public TestMachine(Action<TestMachine> configure)
        {
            configure(this);
        }

        public new void DefineState(
            string name,
            Action[]? onEnter = null,
            Action[]? onUpdate = null,
            Action[]? onExit = null)
            => base.DefineState(name, onEnter, onUpdate, onExit);

        public new void DefineTransition(
            string from,
            string to,
            int priority = 0,
            float delay = 0f,
            Func<bool>? condition = null,
            Func<bool>? guard = null)
            => base.DefineTransition(from, to, priority, delay, condition, guard);

        public new void SetInitialState(string name) => base.SetInitialState(name);
    }

    [Fact]
    public void Capture_ReturnsCurrentStatePreviousStateAndActiveTimers()
    {
        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B");
            m.DefineTransition("A", "B", delay: 1.0f, condition: () => true);
            m.SetInitialState("A");
        });

        machine.Tick(0.1f);
        machine.Tick(0.1f);

        var snapshot = StateMachineDebug.Capture(machine);
        Assert.Equal("A", snapshot.CurrentState);
        Assert.Null(snapshot.PreviousState);
        Assert.Single(snapshot.ActiveDelayTimers);
        var timer = snapshot.ActiveDelayTimers[0];
        Assert.Equal("A", timer.From);
        Assert.Equal("B", timer.To);
        Assert.True(timer.Elapsed > 0f);
        Assert.Equal(1.0f, timer.Required);
    }

    [Fact]
    public void Capture_ExcludesTimersAtZero()
    {
        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B");
            m.DefineTransition("A", "B", delay: 1.0f, condition: () => false);
            m.SetInitialState("A");
        });

        machine.Tick(0.1f);
        machine.Tick(0.1f);

        var snapshot = StateMachineDebug.Capture(machine);
        Assert.Empty(snapshot.ActiveDelayTimers);
    }

    [Fact]
    public void AttachHistoryRecorder_RecordsEntriesOnStateChange_TimestampsMonotonic()
    {
        bool a2b = false;
        bool b2c = false;
        bool c2a = false;

        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B");
            m.DefineState("C");
            m.DefineTransition("A", "B", condition: () => a2b);
            m.DefineTransition("B", "C", condition: () => b2c);
            m.DefineTransition("C", "A", condition: () => c2a);
            m.SetInitialState("A");
        });

        using var recorder = StateMachineDebug.AttachHistoryRecorder(machine);
        machine.Tick(0.1f);

        a2b = true;
        machine.Tick(0.1f);
        a2b = false;
        b2c = true;
        machine.Tick(0.1f);
        b2c = false;
        c2a = true;
        machine.Tick(0.1f);

        var history = StateMachineDebug.GetHistory(machine);
        Assert.Equal(3, history.Count);
        Assert.Equal(("A", "B"), (history[0].FromState, history[0].ToState));
        Assert.Equal(("B", "C"), (history[1].FromState, history[1].ToState));
        Assert.Equal(("C", "A"), (history[2].FromState, history[2].ToState));

        Assert.True(history[0].Timestamp <= history[1].Timestamp);
        Assert.True(history[1].Timestamp <= history[2].Timestamp);
    }

    [Fact]
    public void AttachHistoryRecorder_DisposeUnsubscribes_NoFurtherEntries()
    {
        bool trigger = false;
        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B");
            m.DefineState("C");
            m.DefineTransition("A", "B", condition: () => trigger);
            m.DefineTransition("B", "C", condition: () => trigger);
            m.SetInitialState("A");
        });

        machine.Tick(0.1f);

        IReadOnlyList<StateHistoryEntry> postDispose;
        using (StateMachineDebug.AttachHistoryRecorder(machine))
        {
            trigger = true;
            machine.Tick(0.1f);
            Assert.Equal("B", machine.CurrentState);
            Assert.Single(StateMachineDebug.GetHistory(machine));
        }

        machine.Tick(0.1f);
        Assert.Equal("C", machine.CurrentState);

        postDispose = StateMachineDebug.GetHistory(machine);
        Assert.Empty(postDispose);
    }

    [Fact]
    public void GetHistory_NoRecorder_ReturnsEmpty()
    {
        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.SetInitialState("A");
        });
        machine.Tick(0.1f);

        var history = StateMachineDebug.GetHistory(machine);
        Assert.Empty(history);
    }

    [Fact]
    public void AttachHistoryRecorder_RingBufferDropsOldest_WhenMaxEntriesExceeded()
    {
        int target = 0;
        var states = new[] { "S0", "S1", "S2", "S3", "S4", "S5", "S6" };

        var machine = new TestMachine(m =>
        {
            foreach (var s in states)
                m.DefineState(s);
            for (int i = 0; i < states.Length - 1; i++)
            {
                int captured = i + 1;
                m.DefineTransition(states[i], states[i + 1], condition: () => target >= captured);
            }
            m.SetInitialState("S0");
        });

        using var recorder = StateMachineDebug.AttachHistoryRecorder(machine, maxEntries: 4);
        machine.Tick(0.1f);

        for (int i = 1; i <= 6; i++)
        {
            target = i;
            machine.Tick(0.1f);
        }

        var history = StateMachineDebug.GetHistory(machine);
        Assert.Equal(4, history.Count);
        Assert.Equal(("S2", "S3"), (history[0].FromState, history[0].ToState));
        Assert.Equal(("S3", "S4"), (history[1].FromState, history[1].ToState));
        Assert.Equal(("S4", "S5"), (history[2].FromState, history[2].ToState));
        Assert.Equal(("S5", "S6"), (history[3].FromState, history[3].ToState));
    }
}
