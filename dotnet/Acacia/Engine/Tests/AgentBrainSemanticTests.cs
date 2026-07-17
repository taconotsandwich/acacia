#nullable enable

using System;
using System.Collections.Generic;
using System.Linq;
using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;
using Xunit;
using static Acacia.Engine.Behavior.LayerStatus;

namespace Acacia.Engine.Tests;

public class AgentBrainScenarioTests
{
    [Fact]
    public void EnemyBrain_WalksIdleToCombatToDead_AndInvokesLeaves()
    {
        var driver = BrainTestHarness.Drive<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        var brain = driver.Brain;

        var states = new List<string>();
        driver.OnStateChanged += (_, e) => states.Add(e.ToState);

        // Frame 1: first tick enters the initial state (Idle).
        driver.Tick();
        Assert.Equal("Idle", driver.CurrentState);
        Assert.Equal(0, brain.IdleUpdates); // enter only; update hooks run on later ticks

        // Frame 2: still idle, idle update hook runs.
        driver.Tick();
        Assert.Equal("Idle", driver.CurrentState);
        Assert.Equal(1, brain.IdleUpdates);

        // Frame 3: enemy appears -> transition to Combat (onEnter fires).
        brain.SeesEnemy = true;
        driver.Tick();
        Assert.Equal("Combat", driver.CurrentState);
        Assert.Equal("Idle", driver.PreviousState);
        Assert.Equal(1, brain.CombatEnters);

        // Frames 4-5: Combat body BT ticks the Attack task each frame.
        driver.Tick();
        driver.Tick();
        Assert.Equal("Combat", driver.CurrentState);
        Assert.True(brain.AttackTicks >= 2);
        Assert.Equal(brain.AttackTicks, brain.ScratchAttackCount);

        // Frame 6: the agent dies -> any-state transition to Dead (Combat onExit fires).
        brain.Dead = true;
        driver.Tick();
        Assert.Equal("Dead", driver.CurrentState);
        Assert.Equal(1, brain.CombatExits);
        Assert.Equal(Success, driver.Status); // Dead is a terminal Success state

        Assert.Equal(new[] { "Idle", "Combat", "Dead" }, states);
    }

    [Fact]
    public void EnemyBrain_CombatBtFails_WhenAmmoMissing_StaysInCombat()
    {
        var driver = BrainTestHarness.Drive<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        var brain = driver.Brain;
        brain.HasAmmo = false;
        brain.SeesEnemy = true;

        driver.Tick(); // enter Idle
        driver.Tick(); // Idle -> Combat
        Assert.Equal("Combat", driver.CurrentState);

        driver.Tick(); // Combat body: AmmoAvailable false -> sequence fails, no attack
        Assert.Equal(0, brain.AttackTicks);
        Assert.Equal("Combat", driver.CurrentState); // no transition out, remains in Combat
    }

    [Fact]
    public void ForceState_DrivesRootRegionDirectly()
    {
        var driver = BrainTestHarness.Drive<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        var brain = driver.Brain;

        driver.ForceState("Combat");
        Assert.Equal("Combat", driver.CurrentState);
        Assert.Equal(1, brain.CombatEnters);

        driver.ForceState("Dead");
        Assert.Equal("Dead", driver.CurrentState);
        Assert.Equal(1, brain.CombatExits);
    }

    [Fact]
    public void Reset_ReturnsToInitialStateOnNextTick()
    {
        var driver = BrainTestHarness.Drive<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        var brain = driver.Brain;
        brain.SeesEnemy = true;
        driver.Tick(); // Idle
        driver.Tick(); // Combat
        Assert.Equal("Combat", driver.CurrentState);

        driver.Reset();
        Assert.Null(driver.CurrentState); // uninitialized until next tick

        brain.SeesEnemy = false;
        driver.Tick();
        Assert.Equal("Idle", driver.CurrentState);
    }

    [Fact]
    public void CaptureSnapshot_ReportsActiveState()
    {
        var driver = BrainTestHarness.Drive<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        var brain = driver.Brain;
        brain.SeesEnemy = true;
        driver.Tick();

        var snapshot = driver.CaptureSnapshot();
        Assert.Equal("Idle", snapshot.CurrentState);
    }
}

// ============================================================================
//  Tests: deferred SetGraph swaps
// ============================================================================

public class AgentBrainSwapTests
{
    [Fact]
    public void SetGraph_ResetsToNewGraphInitialState()
    {
        var driver = BrainTestHarness.Drive<PatrolBrain>(PatrolBrain.BuildGraph(), out _);
        var brain = driver.Brain;
        brain.Tired = true;
        driver.Tick(); // Patrol
        driver.Tick(); // Patrol -> Rest
        Assert.Equal("Rest", driver.CurrentState);

        // Swap to a fresh graph instance; no preserveState -> starts at initial (Patrol).
        var swapRef = BrainTestHarness.CacheAsset(PatrolBrain.BuildGraph());
        Assert.True(driver.SetGraph(swapRef));

        driver.Tick(); // pending swap applied, then ticked -> enters Patrol
        Assert.Equal("Patrol", driver.CurrentState);
    }

    [Fact]
    public void SetGraph_PreserveState_ReEntersSameNamedState()
    {
        var driver = BrainTestHarness.Drive<PatrolBrain>(PatrolBrain.BuildGraph(), out _);
        var brain = driver.Brain;
        brain.Tired = true;
        driver.Tick(); // Patrol
        driver.Tick(); // -> Rest
        Assert.Equal("Rest", driver.CurrentState);

        var swapRef = BrainTestHarness.CacheAsset(PatrolBrain.BuildGraph());
        Assert.True(driver.SetGraph(swapRef, preserveState: true));

        driver.Tick(); // applied with preserveState -> re-enters Rest
        Assert.Equal("Rest", driver.CurrentState);
    }

    [Fact]
    public void SetGraph_RaisesGraphChanged_WithBothAssets()
    {
        var firstGraph = PatrolBrain.BuildGraph();
        var driver = BrainTestHarness.Drive<PatrolBrain>(firstGraph, out _);
        driver.Tick();

        GraphChangedEventArgs? captured = null;
        driver.OnGraphChanged += (_, e) => captured = e;

        var secondGraph = PatrolBrain.BuildGraph();
        var swapRef = BrainTestHarness.CacheAsset(secondGraph);
        Assert.True(driver.SetGraph(swapRef));
        driver.Tick(); // apply deferred swap

        Assert.NotNull(captured);
        Assert.Same(firstGraph, captured!.PreviousAsset);
        Assert.Same(secondGraph, captured.NewAsset);
    }

    [Fact]
    public void SetGraph_IncompatibleGraph_ThrowsAndKeepsCurrent()
    {
        var driver = BrainTestHarness.Drive<PatrolBrain>(PatrolBrain.BuildGraph(), out _);
        var brain = driver.Brain;
        driver.Tick();
        Assert.Equal("Patrol", driver.CurrentState);

        // EnemyBrain's graph references leaves (SeesTarget, Attack, ...) that
        // PatrolBrain does not define -> contract violation -> rejected.
        var incompatible = BrainTestHarness.CacheAsset(EnemyBrain.BuildGraph());
        Assert.Throws<BehaviorContractException>(() => driver.SetGraph(incompatible));

        driver.Tick(); // no pending swap; current graph keeps running
        Assert.Equal("Patrol", driver.CurrentState);
        Assert.True(brain.PatrolTicks >= 1);
    }

    [Fact]
    public void SetGraph_FromInsideLeaf_AppliesOnNextTick()
    {
        var firstRef = BrainTestHarness.CacheAsset(WorkerBrain.BuildGraph());
        var driver = BrainTestHarness.Drive<WorkerBrain>(firstRef);
        var brain = driver.Brain;

        // The target graph the leaf will request mid-tick.
        var targetRef = BrainTestHarness.CacheAsset(WorkerBrain.BuildGraph());
        brain.SwapTo = targetRef;

        GraphChangedEventArgs? changed = null;
        driver.OnGraphChanged += (_, e) => changed = e;

        driver.Tick(); // BT root ticks Work on frame 1
        var ticksBefore = brain.WorkTicks;
        Assert.True(ticksBefore >= 1);
        Assert.Equal(firstRef.Id, driver.ActiveAsset.Id);

        // The leaf captured this instance / entity, proving it is instance-bound.
        Assert.Equal(System.Runtime.CompilerServices.RuntimeHelpers.GetHashCode(brain), brain.LeafInstanceHash);
        Assert.Equal(brain.Entity.Inner.Bits, brain.LeafEntityBits);
        Assert.Equal(nameof(WorkerBrain), brain.LeafType);

        // Ask the leaf to request a swap on its next run.
        brain.RequestSwap = true;
        driver.Tick(); // leaf requests SetGraph (deferred); still on old graph this frame
        Assert.True(brain.SwapReturn);
        Assert.Equal(firstRef.Id, driver.ActiveAsset.Id); // deferred: not yet swapped this frame
        Assert.Null(changed); // OnGraphChanged not raised yet

        driver.Tick(); // pending swap applied before the next managed oracle tick
        Assert.Equal(targetRef.Id, driver.ActiveAsset.Id);
        Assert.NotNull(changed);
        Assert.Equal(targetRef.Id, changed!.NewAsset.Id);
        Assert.True(brain.WorkTicks > ticksBefore);
    }

    [Fact]
    public void Brain_InheritsEcsComponentAccessors()
    {
        // A brain inherits Get<T>()/Require<T>()/TryGet<T>() from Component, so
        // leaves can read components on the owning node as a blackboard.
        Assert.True(typeof(Component).IsAssignableFrom(typeof(EnemyBrain)));
        Assert.NotNull(typeof(EnemyBrain).GetMethod(nameof(Component.Get))?.MakeGenericMethod(typeof(BrainMarker)));
        Assert.NotNull(typeof(EnemyBrain).GetMethod(nameof(Component.Require))?.MakeGenericMethod(typeof(BrainMarker)));

        var tryGet = typeof(EnemyBrain)
            .GetMethods()
            .Single(method =>
                method.Name == nameof(Component.TryGet) &&
                method.IsGenericMethodDefinition &&
                method.GetParameters().Length == 1);
        Assert.NotNull(tryGet.MakeGenericMethod(typeof(BrainMarker)));
    }
}

// ============================================================================
//  Tests: multiple brains tick independently
// ============================================================================

public class AgentBrainIndependenceTests
{
    [Fact]
    public void TwoBrainSubclasses_OnSameEntity_TickIndependently()
    {
        var entity = new Entity { Bits = 0x0000_0001_0000_2000UL };

        var enemy = new EnemyBrain
        {
            Entity = new EntityRef(entity),
        };
        var patrol = new PatrolBrain
        {
            Entity = new EntityRef(entity),
        };

        var enemyDriver = BrainTestHarness.Drive(enemy, EnemyBrain.BuildGraph(), out _);
        var patrolDriver = BrainTestHarness.Drive(patrol, PatrolBrain.BuildGraph(), out _);

        // Drive only the enemy a few frames; the patrol brain must not advance.
        enemy.SeesEnemy = true;
        enemyDriver.Tick();
        enemyDriver.Tick();
        Assert.Equal("Combat", enemyDriver.CurrentState);
        Assert.Null(patrolDriver.CurrentState); // never ticked

        // Now drive the patrol brain independently.
        patrol.Tired = true;
        patrolDriver.Tick();
        patrolDriver.Tick();
        Assert.Equal("Rest", patrolDriver.CurrentState);
        Assert.Equal("Combat", enemyDriver.CurrentState); // unaffected
    }

    [Fact]
    public void TwoInstances_OfSameBrain_HaveSeparateState()
    {
        var aDriver = BrainTestHarness.Drive<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        var bDriver = BrainTestHarness.Drive<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        var a = aDriver.Brain;
        var b = bDriver.Brain;

        a.SeesEnemy = true;
        aDriver.Tick();
        aDriver.Tick();
        bDriver.Tick(); // b only just enters Idle

        Assert.Equal("Combat", aDriver.CurrentState);
        Assert.Equal("Idle", bDriver.CurrentState);
        Assert.Equal(0, b.AttackTicks);
    }
}
