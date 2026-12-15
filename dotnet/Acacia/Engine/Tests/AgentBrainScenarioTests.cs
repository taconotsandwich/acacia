#nullable enable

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
