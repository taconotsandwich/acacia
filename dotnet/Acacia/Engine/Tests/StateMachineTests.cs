using System;
using System.Collections.Generic;
using Acacia.Engine.Gameplay;
using Xunit;

namespace Acacia.Engine.Tests;

public class StateMachineTests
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

    // A.1
    [Fact]
    public void Determinism_FixedConditionSequence_ProducesSameStateHistory()
    {
        bool[] script = new bool[] { false, true, true, true, false, false, true, true, false, true };

        string[] Run()
        {
            int tick = 0;
            bool isMoving = false;
            var machine = new TestMachine(m =>
            {
                m.DefineState("Idle");
                m.DefineState("Running");
                m.DefineTransition("Idle", "Running", condition: () => isMoving);
                m.DefineTransition("Running", "Idle", condition: () => !isMoving);
                m.SetInitialState("Idle");
            });

            machine.Tick(0.1f);
            var history = new List<string>();
            for (int i = 0; i < script.Length; i++)
            {
                isMoving = script[i];
                machine.Tick(0.1f);
                history.Add(machine.CurrentState);
                tick++;
            }
            return history.ToArray();
        }

        var first = Run();
        var second = Run();
        Assert.Equal(first, second);
    }

    // A.2
    [Fact]
    public void PriorityOrdering_TwoSimultaneouslySatisfiedTransitions_LowerPriorityWins()
    {
        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B");
            m.DefineState("C");
            m.DefineTransition("A", "B", priority: -1, condition: () => true);
            m.DefineTransition("A", "C", priority: 0, condition: () => true);
            m.SetInitialState("A");
        });

        machine.Tick(0.1f);
        machine.Tick(0.1f);

        Assert.Equal("B", machine.CurrentState);
    }

    // A.3
    [Fact]
    public void SingleTransitionPerTick_TargetHasSatisfiedTransition_OnlyOneStateChange()
    {
        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B");
            m.DefineState("C");
            m.DefineTransition("A", "B", condition: () => true);
            m.DefineTransition("B", "C", condition: () => true);
            m.SetInitialState("A");
        });

        int changedCount = 0;
        machine.OnStateChanged += (_, _) => changedCount++;

        machine.Tick(0.1f);
        machine.Tick(0.1f);

        Assert.Equal("B", machine.CurrentState);
        Assert.Equal(1, changedCount);
    }

    // A.4
    [Fact]
    public void DelayTimerCorrectness_ConditionFalseAtTick5_FiresAt1secondFromReset()
    {
        int postInitTick = 0;
        bool ConditionFn() => postInitTick != 5;

        var machine = new TestMachine(m =>
        {
            m.DefineState("Idle");
            m.DefineState("Running");
            m.DefineTransition("Idle", "Running", delay: 1.0f, condition: ConditionFn);
            m.SetInitialState("Idle");
        });

        machine.Tick(0.1f);

        for (postInitTick = 1; postInitTick <= 10; postInitTick++)
        {
            machine.Tick(0.1f);
            Assert.Equal("Idle", machine.CurrentState);
        }

        int firedAtTick = -1;
        for (postInitTick = 11; postInitTick <= 20; postInitTick++)
        {
            machine.Tick(0.1f);
            if (machine.CurrentState == "Running" && firedAtTick == -1)
                firedAtTick = postInitTick;
        }

        Assert.Equal(15, firedAtTick);
        Assert.Equal("Running", machine.CurrentState);
    }

    // A.5
    [Fact]
    public void AnyStatePrecedence_StateSpecificPriority100_AnyStateNegative100_StateSpecificWins()
    {
        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B");
            m.DefineState("Dead");
            m.DefineTransition("A", "B", priority: 100, condition: () => true);
            m.DefineTransition("*", "Dead", priority: -100, condition: () => true);
            m.SetInitialState("A");
        });

        machine.Tick(0.1f);
        machine.Tick(0.1f);

        Assert.Equal("B", machine.CurrentState);
    }

    // B.6
    [Fact]
    public void FullLifecycle_IdleRunningJumpingIdle_FiresEventOncePerTransition()
    {
        bool isMoving = false;
        bool jumpPressed = false;
        bool isGrounded = false;

        var machine = new TestMachine(m =>
        {
            m.DefineState("Idle");
            m.DefineState("Running");
            m.DefineState("Jumping");
            m.DefineTransition("Idle", "Running", condition: () => isMoving);
            m.DefineTransition("Running", "Jumping", condition: () => jumpPressed);
            m.DefineTransition("Jumping", "Idle", condition: () => isGrounded);
            m.SetInitialState("Idle");
        });

        var events = new List<(string From, string To)>();
        machine.OnStateChanged += (_, e) => events.Add((e.FromState, e.ToState));

        machine.Tick(0.1f);
        Assert.Equal("Idle", machine.CurrentState);

        isMoving = true;
        machine.Tick(0.1f);
        Assert.Equal("Running", machine.CurrentState);

        isMoving = false;
        jumpPressed = true;
        machine.Tick(0.1f);
        Assert.Equal("Jumping", machine.CurrentState);

        jumpPressed = false;
        isGrounded = true;
        machine.Tick(0.1f);
        Assert.Equal("Idle", machine.CurrentState);

        Assert.Equal(3, events.Count);
        Assert.Equal(("Idle", "Running"), events[0]);
        Assert.Equal(("Running", "Jumping"), events[1]);
        Assert.Equal(("Jumping", "Idle"), events[2]);
    }

    // B.7
    [Fact]
    public void DelayedTransition_FiresOnExactTickAfterDelay_RunsOnEnterAtThatTick()
    {
        int currentTick = 0;
        int enteredAtTick = -1;
        bool firedYet = false;

        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B", onEnter: new Action[]
            {
                () =>
                {
                    if (!firedYet)
                    {
                        enteredAtTick = currentTick;
                        firedYet = true;
                    }
                },
            });
            m.DefineTransition("A", "B", delay: 0.5f, condition: () => true);
            m.SetInitialState("A");
        });

        machine.Tick(0.1f);

        for (currentTick = 1; currentTick <= 4; currentTick++)
        {
            machine.Tick(0.1f);
            Assert.Equal("A", machine.CurrentState);
        }

        currentTick = 5;
        machine.Tick(0.1f);
        Assert.Equal("B", machine.CurrentState);
        Assert.Equal(5, enteredAtTick);
    }

    // B.8
    [Fact]
    public void DisabledLifecycle_NoTicksCalled_StatePreserved_ResumesCorrectlyOnNextTick()
    {
        bool isMoving = false;
        var machine = new TestMachine(m =>
        {
            m.DefineState("Idle");
            m.DefineState("Running");
            m.DefineTransition("Idle", "Running", condition: () => isMoving);
            m.DefineTransition("Running", "Idle", condition: () => !isMoving);
            m.SetInitialState("Idle");
        });

        machine.Tick(0.1f);
        Assert.Equal("Idle", machine.CurrentState);

        // Simulate 100 frames where the owning entity is disabled by simply not calling Tick.
        // The machine state must be preserved through the gap.
        for (int gapFrame = 0; gapFrame < 100; gapFrame++)
        {
            Assert.Equal("Idle", machine.CurrentState);
        }

        isMoving = true;
        machine.Tick(0.1f);
        Assert.Equal("Running", machine.CurrentState);
    }

    // B.9
    [Fact]
    public void GuardConditionRejection_GuardFalseAfterDelay_TimerResetsThenFiresOnNextSustainedTrueWithGuardTrue()
    {
        bool condition = true;
        bool guard = false;

        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B");
            m.DefineTransition("A", "B", delay: 0.5f, condition: () => condition, guard: () => guard);
            m.SetInitialState("A");
        });

        machine.Tick(0.1f);

        for (int i = 0; i < 5; i++)
            machine.Tick(0.1f);
        Assert.Equal("A", machine.CurrentState);
        Assert.Equal(0f, machine.GetDelayTimer("A", "B"));

        guard = true;
        for (int i = 0; i < 4; i++)
        {
            machine.Tick(0.1f);
            Assert.Equal("A", machine.CurrentState);
        }

        machine.Tick(0.1f);
        Assert.Equal("B", machine.CurrentState);
    }

    // B.10
    [Fact]
    public void AnyStateToDead_FromEveryNonDeadState_TransitionFires()
    {
        TestMachine Build(bool[] flags)
        {
            return new TestMachine(m =>
            {
                m.DefineState("Patrol");
                m.DefineState("Alert");
                m.DefineState("Chase");
                m.DefineState("Attack");
                m.DefineState("Dead");
                m.DefineTransition("Patrol", "Alert", condition: () => flags[0]);
                m.DefineTransition("Alert", "Chase", condition: () => flags[1]);
                m.DefineTransition("Chase", "Attack", condition: () => flags[2]);
                m.DefineTransition("*", "Dead", priority: -100, condition: () => flags[3]);
                m.SetInitialState("Patrol");
            });
        }

        string[] nonDeadStates = new[] { "Patrol", "Alert", "Chase", "Attack" };
        foreach (var start in nonDeadStates)
        {
            var flags = new bool[4];
            var machine = Build(flags);
            machine.Tick(0.1f);
            if (start != "Patrol")
                machine.ForceTransition(start);
            Assert.Equal(start, machine.CurrentState);

            flags[3] = true;
            machine.Tick(0.1f);
            Assert.Equal("Dead", machine.CurrentState);
        }

        var deadFlags = new bool[4];
        var dead = Build(deadFlags);
        dead.Tick(0.1f);
        dead.ForceTransition("Dead");
        int changes = 0;
        dead.OnStateChanged += (_, _) => changes++;
        deadFlags[3] = true;
        dead.Tick(0.1f);
        dead.Tick(0.1f);
        Assert.Equal("Dead", dead.CurrentState);
        Assert.Equal(0, changes);
    }

    // B.11
    [Fact]
    public void MultipleMachinesIndependence_LocomotionTransition_DoesNotAffectWeapon()
    {
        bool isMoving = false;
        bool drawPressed = false;

        var locomotion = new TestMachine(m =>
        {
            m.DefineState("Idle");
            m.DefineState("Running");
            m.DefineTransition("Idle", "Running", condition: () => isMoving);
            m.SetInitialState("Idle");
        });

        var weapon = new TestMachine(m =>
        {
            m.DefineState("Holstered");
            m.DefineState("Drawn");
            m.DefineTransition("Holstered", "Drawn", condition: () => drawPressed);
            m.SetInitialState("Holstered");
        });

        locomotion.Tick(0.1f);
        weapon.Tick(0.1f);

        isMoving = true;
        locomotion.Tick(0.1f);
        weapon.Tick(0.1f);

        Assert.Equal("Running", locomotion.CurrentState);
        Assert.Equal("Holstered", weapon.CurrentState);

        isMoving = false;
        drawPressed = true;
        locomotion.Tick(0.1f);
        weapon.Tick(0.1f);

        Assert.Equal("Running", locomotion.CurrentState);
        Assert.Equal("Drawn", weapon.CurrentState);
    }

    // B.12
    [Fact]
    public void ForceTransition_FromIdleWithoutSatisfiedConditions_TargetEntered_EventWasForcedTrue()
    {
        var actionLog = new List<string>();

        var machine = new TestMachine(m =>
        {
            m.DefineState("Idle",
                onEnter: new Action[] { () => actionLog.Add("enter:Idle") },
                onExit: new Action[] { () => actionLog.Add("exit:Idle") });
            m.DefineState("Running",
                onEnter: new Action[] { () => actionLog.Add("enter:Running") },
                onExit: new Action[] { () => actionLog.Add("exit:Running") });
            m.DefineTransition("Idle", "Running", condition: () => false);
            m.SetInitialState("Idle");
        });

        StateChangedEventArgs? captured = null;
        machine.OnStateChanged += (_, e) => captured = e;

        machine.Tick(0.1f);
        Assert.Equal("Idle", machine.CurrentState);

        actionLog.Clear();
        machine.ForceTransition("Running");

        Assert.Equal("Running", machine.CurrentState);
        Assert.Equal(new[] { "exit:Idle", "enter:Running" }, actionLog);
        Assert.NotNull(captured);
        Assert.True(captured!.WasForced);
        Assert.Equal("Idle", captured.FromState);
        Assert.Equal("Running", captured.ToState);
    }

    // C.13
    [Fact]
    public void EmptyStateMachine_OneStateNoTransitions_TicksWithoutCrash()
    {
        var machine = new TestMachine(m =>
        {
            m.DefineState("Idle");
            m.SetInitialState("Idle");
        });

        for (int i = 0; i < 100; i++)
        {
            machine.Tick(0.1f);
            Assert.Equal("Idle", machine.CurrentState);
        }
    }

    // C.14
    [Fact]
    public void ConditionThrows_ExceptionPropagatesToCaller_FsmStateIntact()
    {
        bool shouldThrow = true;
        bool conditionAllow = false;

        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B");
            m.DefineTransition("A", "B", condition: () =>
            {
                if (shouldThrow)
                    throw new InvalidOperationException("boom");
                return conditionAllow;
            });
            m.SetInitialState("A");
        });

        machine.Tick(0.1f);
        Assert.Equal("A", machine.CurrentState);

        Assert.Throws<InvalidOperationException>(() => machine.Tick(0.1f));

        Assert.Equal("A", machine.CurrentState);
        Assert.True(machine.IsInitialized);

        shouldThrow = false;
        machine.Tick(0.1f);
        Assert.Equal("A", machine.CurrentState);

        conditionAllow = true;
        machine.Tick(0.1f);
        Assert.Equal("B", machine.CurrentState);
    }

    // C.15
    [Fact]
    public void CircularDelayedTransitions_NoInfiniteLoop_OneTransitionPerTick()
    {
        var machine = new TestMachine(m =>
        {
            m.DefineState("A");
            m.DefineState("B");
            m.DefineTransition("A", "B", delay: 0.5f, condition: () => true);
            m.DefineTransition("B", "A", delay: 0.5f, condition: () => true);
            m.SetInitialState("A");
        });

        int changeCount = 0;
        var sequence = new List<string>();
        machine.OnStateChanged += (_, e) =>
        {
            changeCount++;
            sequence.Add($"{e.FromState}->{e.ToState}");
        };

        for (int i = 0; i < 30; i++)
            machine.Tick(0.1f);

        Assert.True(changeCount >= 2,
            $"expected at least 2 transitions to confirm both directions can fire, got {changeCount}");
        Assert.True(changeCount <= 30,
            $"expected at most one transition per tick, got {changeCount}");

        Assert.Equal("A->B", sequence[0]);
        Assert.Equal("B->A", sequence[1]);
    }

    // C.16
    [Fact]
    public void ForceTransitionTargetUndefined_ThrowsArgumentException()
    {
        var machine = new TestMachine(m =>
        {
            m.DefineState("Idle");
            m.SetInitialState("Idle");
        });

        machine.Tick(0.1f);

        Assert.Throws<ArgumentException>(() => machine.ForceTransition("Nonexistent"));
    }

    [Fact]
    public void RestoreState_BeforeFirstTick_NextTickRunsOnEnterForRestoredState()
    {
        var actionLog = new List<string>();

        var machine = new TestMachine(m =>
        {
            m.DefineState("Idle",
                onEnter: new Action[] { () => actionLog.Add("enter:Idle") });
            m.DefineState("Running",
                onEnter: new Action[] { () => actionLog.Add("enter:Running") });
            m.DefineState("Jumping",
                onEnter: new Action[] { () => actionLog.Add("enter:Jumping") });
            m.DefineTransition("Idle", "Running", condition: () => false);
            m.SetInitialState("Idle");
        });

        machine.RestoreState("Jumping");
        Assert.Equal("Jumping", machine.CurrentState);
        Assert.False(machine.IsInitialized);

        machine.Tick(0.1f);
        Assert.Equal("Jumping", machine.CurrentState);
        Assert.True(machine.IsInitialized);
        Assert.Equal(new[] { "enter:Jumping" }, actionLog);
    }
}
