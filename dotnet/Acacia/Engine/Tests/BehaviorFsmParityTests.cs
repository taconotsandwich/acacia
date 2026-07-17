using System;
using System.Collections.Generic;
using Acacia.Engine.Behavior;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Ports the v1 <c>StateMachineTests</c> suite to the behavior-graph kernel. Each v1 test is
/// reconstructed as a single-FSM-region descriptor plus a <see cref="LeafTable"/> binding the
/// conditions/actions by name, asserting identical FSM semantics in the new kernel.
/// </summary>
public class BehaviorFsmParityTests
{
    // A.1
    [Fact]
    public void Determinism_FixedConditionSequence_ProducesSameStateHistory()
    {
        bool[] script = new bool[] { false, true, true, true, false, false, true, true, false, true };

        string[] Run()
        {
            bool isMoving = false;
            var leaves = new LeafTable();
            leaves.Condition("IsMoving", () => isMoving);
            leaves.Condition("IsStopped", () => !isMoving);

            var builder = new GraphBuilder();
            var fsm = builder.Fsm("M", "Idle", root: true);
            fsm.State("Idle");
            fsm.State("Running");
            fsm.Transition("Idle", "Running", condition: "IsMoving");
            fsm.Transition("Running", "Idle", condition: "IsStopped");

            var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
            runner.Tick(0.1f);

            var history = new List<string>();
            for (int i = 0; i < script.Length; i++)
            {
                isMoving = script[i];
                runner.Tick(0.1f);
                history.Add(runner.CurrentState!);
            }

            return history.ToArray();
        }

        Assert.Equal(Run(), Run());
    }

    // A.2
    [Fact]
    public void PriorityOrdering_TwoSimultaneouslySatisfiedTransitions_LowerPriorityWins()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "A", root: true);
        fsm.State("A");
        fsm.State("B");
        fsm.State("C");
        fsm.Transition("A", "B", priority: -1, condition: "True");
        fsm.Transition("A", "C", priority: 0, condition: "True");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);
        runner.Tick(0.1f);

        Assert.Equal("B", runner.CurrentState);
    }

    // A.3
    [Fact]
    public void SingleTransitionPerTick_TargetHasSatisfiedTransition_OnlyOneStateChange()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "A", root: true);
        fsm.State("A");
        fsm.State("B");
        fsm.State("C");
        fsm.Transition("A", "B", condition: "True");
        fsm.Transition("B", "C", condition: "True");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        int changedCount = 0;
        runner.OnStateChanged += (_, _) => changedCount++;

        runner.Tick(0.1f);
        runner.Tick(0.1f);

        Assert.Equal("B", runner.CurrentState);
        // One change for the initial-state entry + one for A->B.
        Assert.Equal(2, changedCount);
    }

    // A.4
    [Fact]
    public void DelayTimerCorrectness_ConditionFalseAtTick5_FiresAt1secondFromReset()
    {
        int postInitTick = 0;
        var leaves = new LeafTable();
        leaves.Condition("Cond", () => postInitTick != 5);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "Idle", root: true);
        fsm.State("Idle");
        fsm.State("Running");
        fsm.Transition("Idle", "Running", delay: 1.0f, condition: "Cond");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);

        for (postInitTick = 1; postInitTick <= 10; postInitTick++)
        {
            runner.Tick(0.1f);
            Assert.Equal("Idle", runner.CurrentState);
        }

        int firedAtTick = -1;
        for (postInitTick = 11; postInitTick <= 20; postInitTick++)
        {
            runner.Tick(0.1f);
            if (runner.CurrentState == "Running" && firedAtTick == -1)
                firedAtTick = postInitTick;
        }

        Assert.Equal(15, firedAtTick);
        Assert.Equal("Running", runner.CurrentState);
    }

    // A.5
    [Fact]
    public void AnyStatePrecedence_StateSpecificPriority100_AnyStateNegative100_StateSpecificWins()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "A", root: true);
        fsm.State("A");
        fsm.State("B");
        fsm.State("Dead");
        fsm.Transition("A", "B", priority: 100, condition: "True");
        fsm.Transition("*", "Dead", priority: -100, condition: "True");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);
        runner.Tick(0.1f);

        Assert.Equal("B", runner.CurrentState);
    }

    // B.6
    [Fact]
    public void FullLifecycle_IdleRunningJumpingIdle_FiresEventOncePerTransition()
    {
        bool isMoving = false;
        bool jumpPressed = false;
        bool isGrounded = false;

        var leaves = new LeafTable();
        leaves.Condition("IsMoving", () => isMoving);
        leaves.Condition("JumpPressed", () => jumpPressed);
        leaves.Condition("IsGrounded", () => isGrounded);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "Idle", root: true);
        fsm.State("Idle");
        fsm.State("Running");
        fsm.State("Jumping");
        fsm.Transition("Idle", "Running", condition: "IsMoving");
        fsm.Transition("Running", "Jumping", condition: "JumpPressed");
        fsm.Transition("Jumping", "Idle", condition: "IsGrounded");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        var events = new List<(string? From, string To)>();
        runner.OnStateChanged += (_, e) => events.Add((e.FromState, e.ToState));

        runner.Tick(0.1f);
        Assert.Equal("Idle", runner.CurrentState);

        isMoving = true;
        runner.Tick(0.1f);
        Assert.Equal("Running", runner.CurrentState);

        isMoving = false;
        jumpPressed = true;
        runner.Tick(0.1f);
        Assert.Equal("Jumping", runner.CurrentState);

        jumpPressed = false;
        isGrounded = true;
        runner.Tick(0.1f);
        Assert.Equal("Idle", runner.CurrentState);

        // Initial entry event + 3 transitions.
        Assert.Equal(4, events.Count);
        Assert.Equal((null, "Idle"), events[0]);
        Assert.Equal(("Idle", "Running"), events[1]);
        Assert.Equal(("Running", "Jumping"), events[2]);
        Assert.Equal(("Jumping", "Idle"), events[3]);
    }

    // B.7
    [Fact]
    public void DelayedTransition_FiresOnExactTickAfterDelay_RunsOnEnterAtThatTick()
    {
        int currentTick = 0;
        int enteredAtTick = -1;
        bool firedYet = false;

        var leaves = new LeafTable();
        leaves.Condition("True", () => true);
        leaves.Action("EnterB", () =>
        {
            if (!firedYet)
            {
                enteredAtTick = currentTick;
                firedYet = true;
            }
        });

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "A", root: true);
        fsm.State("A");
        fsm.State("B", onEnter: new[] { "EnterB" });
        fsm.Transition("A", "B", delay: 0.5f, condition: "True");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);

        for (currentTick = 1; currentTick <= 4; currentTick++)
        {
            runner.Tick(0.1f);
            Assert.Equal("A", runner.CurrentState);
        }

        currentTick = 5;
        runner.Tick(0.1f);
        Assert.Equal("B", runner.CurrentState);
        Assert.Equal(5, enteredAtTick);
    }

    // B.8
    [Fact]
    public void DisabledLifecycle_NoTicksCalled_StatePreserved_ResumesCorrectlyOnNextTick()
    {
        bool isMoving = false;
        var leaves = new LeafTable();
        leaves.Condition("IsMoving", () => isMoving);
        leaves.Condition("IsStopped", () => !isMoving);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "Idle", root: true);
        fsm.State("Idle");
        fsm.State("Running");
        fsm.Transition("Idle", "Running", condition: "IsMoving");
        fsm.Transition("Running", "Idle", condition: "IsStopped");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);
        Assert.Equal("Idle", runner.CurrentState);

        for (int gapFrame = 0; gapFrame < 100; gapFrame++)
            Assert.Equal("Idle", runner.CurrentState);

        isMoving = true;
        runner.Tick(0.1f);
        Assert.Equal("Running", runner.CurrentState);
    }

    // B.9
    [Fact]
    public void GuardConditionRejection_GuardFalseAfterDelay_TimerResetsThenFiresOnNextSustainedTrueWithGuardTrue()
    {
        bool condition = true;
        bool guard = false;

        var leaves = new LeafTable();
        leaves.Condition("Cond", () => condition);
        leaves.Condition("Guard", () => guard);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "A", root: true);
        fsm.State("A");
        fsm.State("B");
        fsm.Transition("A", "B", delay: 0.5f, condition: "Cond", guard: "Guard");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);

        for (int i = 0; i < 5; i++)
            runner.Tick(0.1f);
        Assert.Equal("A", runner.CurrentState);

        guard = true;
        for (int i = 0; i < 4; i++)
        {
            runner.Tick(0.1f);
            Assert.Equal("A", runner.CurrentState);
        }

        runner.Tick(0.1f);
        Assert.Equal("B", runner.CurrentState);
    }

    // B.10
    [Fact]
    public void AnyStateToDead_FromEveryNonDeadState_TransitionFires()
    {
        ManagedBehaviorOracle Build(bool[] flags)
        {
            var leaves = new LeafTable();
            leaves.Condition("F0", () => flags[0]);
            leaves.Condition("F1", () => flags[1]);
            leaves.Condition("F2", () => flags[2]);
            leaves.Condition("F3", () => flags[3]);

            var builder = new GraphBuilder();
            var fsm = builder.Fsm("M", "Patrol", root: true);
            fsm.State("Patrol");
            fsm.State("Alert");
            fsm.State("Chase");
            fsm.State("Attack");
            fsm.State("Dead");
            fsm.Transition("Patrol", "Alert", condition: "F0");
            fsm.Transition("Alert", "Chase", condition: "F1");
            fsm.Transition("Chase", "Attack", condition: "F2");
            fsm.Transition("*", "Dead", priority: -100, condition: "F3");

            return new ManagedBehaviorOracle(builder.Build(), leaves);
        }

        string[] nonDeadStates = new[] { "Patrol", "Alert", "Chase", "Attack" };
        foreach (var start in nonDeadStates)
        {
            var flags = new bool[4];
            var runner = Build(flags);
            runner.Tick(0.1f);
            if (start != "Patrol")
                runner.ForceState(start);
            Assert.Equal(start, runner.CurrentState);

            flags[3] = true;
            runner.Tick(0.1f);
            Assert.Equal("Dead", runner.CurrentState);
        }

        var deadFlags = new bool[4];
        var dead = Build(deadFlags);
        dead.Tick(0.1f);
        dead.ForceState("Dead");
        int changes = 0;
        dead.OnStateChanged += (_, _) => changes++;
        deadFlags[3] = true;
        dead.Tick(0.1f);
        dead.Tick(0.1f);
        Assert.Equal("Dead", dead.CurrentState);
        Assert.Equal(0, changes);
    }

    // B.11 -- two independent root runners (kernel models "multiple machines" as separate graphs).
    [Fact]
    public void MultipleMachinesIndependence_LocomotionTransition_DoesNotAffectWeapon()
    {
        bool isMoving = false;
        bool drawPressed = false;

        var locoLeaves = new LeafTable();
        locoLeaves.Condition("IsMoving", () => isMoving);
        var locoBuilder = new GraphBuilder();
        var loco = locoBuilder.Fsm("Loco", "Idle", root: true);
        loco.State("Idle");
        loco.State("Running");
        loco.Transition("Idle", "Running", condition: "IsMoving");
        var locomotion = new ManagedBehaviorOracle(locoBuilder.Build(), locoLeaves);

        var weapLeaves = new LeafTable();
        weapLeaves.Condition("DrawPressed", () => drawPressed);
        var weapBuilder = new GraphBuilder();
        var weap = weapBuilder.Fsm("Weap", "Holstered", root: true);
        weap.State("Holstered");
        weap.State("Drawn");
        weap.Transition("Holstered", "Drawn", condition: "DrawPressed");
        var weapon = new ManagedBehaviorOracle(weapBuilder.Build(), weapLeaves);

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
    public void ForceState_FromIdleWithoutSatisfiedConditions_TargetEntered_EventWasForcedTrue()
    {
        var actionLog = new List<string>();

        var leaves = new LeafTable();
        leaves.Condition("False", () => false);
        leaves.Action("EnterIdle", () => actionLog.Add("enter:Idle"));
        leaves.Action("ExitIdle", () => actionLog.Add("exit:Idle"));
        leaves.Action("EnterRunning", () => actionLog.Add("enter:Running"));
        leaves.Action("ExitRunning", () => actionLog.Add("exit:Running"));

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "Idle", root: true);
        fsm.State("Idle", onEnter: new[] { "EnterIdle" }, onExit: new[] { "ExitIdle" });
        fsm.State("Running", onEnter: new[] { "EnterRunning" }, onExit: new[] { "ExitRunning" });
        fsm.Transition("Idle", "Running", condition: "False");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        StateChangedEventArgs? captured = null;
        runner.OnStateChanged += (_, e) => captured = e;

        runner.Tick(0.1f);
        Assert.Equal("Idle", runner.CurrentState);

        actionLog.Clear();
        runner.ForceState("Running");

        Assert.Equal("Running", runner.CurrentState);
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
        var leaves = new LeafTable();
        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "Idle", root: true);
        fsm.State("Idle");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        for (int i = 0; i < 100; i++)
        {
            runner.Tick(0.1f);
            Assert.Equal("Idle", runner.CurrentState);
        }
    }

    // C.14
    [Fact]
    public void ConditionThrows_ExceptionPropagatesToCaller_FsmStateIntact()
    {
        bool shouldThrow = true;
        bool conditionAllow = false;

        var leaves = new LeafTable();
        leaves.Condition("Cond", () =>
        {
            if (shouldThrow)
                throw new InvalidOperationException("boom");
            return conditionAllow;
        });

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "A", root: true);
        fsm.State("A");
        fsm.State("B");
        fsm.Transition("A", "B", condition: "Cond");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);
        Assert.Equal("A", runner.CurrentState);

        Assert.Throws<InvalidOperationException>(() => runner.Tick(0.1f));
        Assert.Equal("A", runner.CurrentState);

        shouldThrow = false;
        runner.Tick(0.1f);
        Assert.Equal("A", runner.CurrentState);

        conditionAllow = true;
        runner.Tick(0.1f);
        Assert.Equal("B", runner.CurrentState);
    }

    // C.15
    [Fact]
    public void CircularDelayedTransitions_NoInfiniteLoop_OneTransitionPerTick()
    {
        var leaves = new LeafTable();
        leaves.Condition("True", () => true);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "A", root: true);
        fsm.State("A");
        fsm.State("B");
        fsm.Transition("A", "B", delay: 0.5f, condition: "True");
        fsm.Transition("B", "A", delay: 0.5f, condition: "True");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        int changeCount = 0;
        var sequence = new List<string>();
        runner.OnStateChanged += (_, e) =>
        {
            // Skip the initial entry (FromState == null) to mirror v1 transition counting.
            if (e.FromState is null)
                return;
            changeCount++;
            sequence.Add($"{e.FromState}->{e.ToState}");
        };

        for (int i = 0; i < 30; i++)
            runner.Tick(0.1f);

        Assert.True(changeCount >= 2, $"expected >= 2 transitions, got {changeCount}");
        Assert.True(changeCount <= 30, $"expected <= 30 transitions, got {changeCount}");
        Assert.Equal("A->B", sequence[0]);
        Assert.Equal("B->A", sequence[1]);
    }

    // C.16
    [Fact]
    public void ForceStateTargetUndefined_ThrowsArgumentException()
    {
        var leaves = new LeafTable();
        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "Idle", root: true);
        fsm.State("Idle");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);
        runner.Tick(0.1f);

        Assert.Throws<ArgumentException>(() => runner.ForceState("Nonexistent"));
    }
}
