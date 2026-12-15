#nullable enable

using Xunit;

namespace Acacia.Engine.Tests;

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
