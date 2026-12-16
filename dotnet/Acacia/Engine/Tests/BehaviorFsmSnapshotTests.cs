using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Ports the v1 100-tick and 200-tick replay snapshots to the behavior-graph kernel, proving the
/// FSM region reproduces the v1 state sequence exactly (determinism, delays, guard rejection,
/// priority tiebreak, forced transitions, any-state precedence).
/// </summary>
public class BehaviorFsmSnapshotTests
{
    [Fact]
    public void Replay100Tick_FiveStateScenarioWithDelaysAndGuard_MatchesExpectedStateSequence()
    {
        bool wantsToRun = false;
        bool guardReady = false;
        bool runRouteA = false;
        bool runRouteB = false;
        bool panic = false;

        var leaves = new LeafTable();
        leaves.Condition("WantsToRun", () => wantsToRun);
        leaves.Condition("GuardReady", () => guardReady);
        leaves.Condition("RunBoth", () => runRouteA && runRouteB);
        leaves.Condition("NotRouteA", () => !runRouteA);
        leaves.Condition("NotRouteB", () => !runRouteB);
        leaves.Condition("Panic", () => panic);
        leaves.Condition("NotPanic", () => !panic);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "Idle", root: true);
        fsm.State("Idle");
        fsm.State("Charge");
        fsm.State("RunA");
        fsm.State("RunB");
        fsm.State("Panic");
        fsm.Transition("Idle", "Charge", delay: 0.5f, condition: "WantsToRun", guard: "GuardReady");
        fsm.Transition("Charge", "RunA", priority: -1, condition: "RunBoth");
        fsm.Transition("Charge", "RunB", priority: 0, condition: "RunBoth");
        fsm.Transition("RunA", "Idle", condition: "NotRouteA");
        fsm.Transition("RunB", "Idle", condition: "NotRouteB");
        fsm.Transition("*", "Panic", priority: -100, condition: "Panic");
        fsm.Transition("Panic", "Idle", condition: "NotPanic");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);

        var log = new List<string>();
        for (int tick = 0; tick < 100; tick++)
        {
            if (tick == 1)
                wantsToRun = true;
            if (tick == 3)
                wantsToRun = false;
            if (tick == 10)
                wantsToRun = true;
            if (tick == 20)
                guardReady = true;
            if (tick == 30)
            {
                runRouteA = true;
                runRouteB = true;
            }
            if (tick == 40)
                runRouteA = false;
            if (tick == 41)
                wantsToRun = false;
            if (tick == 50)
            {
                panic = true;
                runner.ForceState("Panic");
            }
            if (tick == 60)
                panic = false;
            if (tick == 75)
                panic = true;
            if (tick == 85)
                panic = false;

            runner.Tick(0.1f);
            log.Add($"{tick:000} {runner.CurrentState}");
        }

        string[] expected = new[]
        {
            "000 Idle",
            "001 Idle",
            "002 Idle",
            "003 Idle",
            "004 Idle",
            "005 Idle",
            "006 Idle",
            "007 Idle",
            "008 Idle",
            "009 Idle",
            "010 Idle",
            "011 Idle",
            "012 Idle",
            "013 Idle",
            "014 Idle",
            "015 Idle",
            "016 Idle",
            "017 Idle",
            "018 Idle",
            "019 Idle",
            "020 Idle",
            "021 Idle",
            "022 Idle",
            "023 Idle",
            "024 Charge",
            "025 Charge",
            "026 Charge",
            "027 Charge",
            "028 Charge",
            "029 Charge",
            "030 RunA",
            "031 RunA",
            "032 RunA",
            "033 RunA",
            "034 RunA",
            "035 RunA",
            "036 RunA",
            "037 RunA",
            "038 RunA",
            "039 RunA",
            "040 Idle",
            "041 Idle",
            "042 Idle",
            "043 Idle",
            "044 Idle",
            "045 Idle",
            "046 Idle",
            "047 Idle",
            "048 Idle",
            "049 Idle",
            "050 Panic",
            "051 Panic",
            "052 Panic",
            "053 Panic",
            "054 Panic",
            "055 Panic",
            "056 Panic",
            "057 Panic",
            "058 Panic",
            "059 Panic",
            "060 Idle",
            "061 Idle",
            "062 Idle",
            "063 Idle",
            "064 Idle",
            "065 Idle",
            "066 Idle",
            "067 Idle",
            "068 Idle",
            "069 Idle",
            "070 Idle",
            "071 Idle",
            "072 Idle",
            "073 Idle",
            "074 Idle",
            "075 Panic",
            "076 Panic",
            "077 Panic",
            "078 Panic",
            "079 Panic",
            "080 Panic",
            "081 Panic",
            "082 Panic",
            "083 Panic",
            "084 Panic",
            "085 Idle",
            "086 Idle",
            "087 Idle",
            "088 Idle",
            "089 Idle",
            "090 Idle",
            "091 Idle",
            "092 Idle",
            "093 Idle",
            "094 Idle",
            "095 Idle",
            "096 Idle",
            "097 Idle",
            "098 Idle",
            "099 Idle",
        };

        Assert.Equal(expected, log);
    }

    [Fact]
    public void Replay200TickEnemyAi_PatrolAlertChaseAttackDead_MatchesExpectedSequence()
    {
        bool canSeePlayer = false;
        bool isPlayerConfirmed = false;
        bool isInAttackRange = false;
        bool isOutOfAttackRange = false;
        bool lostPlayer = false;
        bool isDead = false;
        bool searchTimerExpired = false;

        var leaves = new LeafTable();
        leaves.Condition("CanSeePlayer", () => canSeePlayer);
        leaves.Condition("IsPlayerConfirmed", () => isPlayerConfirmed);
        leaves.Condition("SearchTimerExpired", () => searchTimerExpired);
        leaves.Condition("IsInAttackRange", () => isInAttackRange);
        leaves.Condition("LostPlayer", () => lostPlayer);
        leaves.Condition("IsOutOfAttackRange", () => isOutOfAttackRange);
        leaves.Condition("IsDead", () => isDead);

        var builder = new GraphBuilder();
        var fsm = builder.Fsm("M", "Patrol", root: true);
        fsm.State("Patrol");
        fsm.State("Alert");
        fsm.State("Chase");
        fsm.State("Attack");
        fsm.State("Dead");
        fsm.Transition("Patrol", "Alert", delay: 1.5f, condition: "CanSeePlayer", guard: "CanSeePlayer");
        fsm.Transition("Alert", "Chase", condition: "IsPlayerConfirmed");
        fsm.Transition("Alert", "Patrol", priority: 10, condition: "SearchTimerExpired");
        fsm.Transition("Chase", "Attack", condition: "IsInAttackRange");
        fsm.Transition("Chase", "Alert", priority: -1, condition: "LostPlayer");
        fsm.Transition("Attack", "Chase", condition: "IsOutOfAttackRange");
        fsm.Transition("*", "Dead", priority: -100, condition: "IsDead");

        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);

        var log = new List<string>();
        for (int tick = 0; tick < 200; tick++)
        {
            if (tick == 10)
                canSeePlayer = true;
            if (tick == 30)
                isPlayerConfirmed = true;
            if (tick == 40)
            {
                isInAttackRange = true;
                isOutOfAttackRange = false;
            }
            if (tick == 60)
            {
                isInAttackRange = false;
                isOutOfAttackRange = true;
            }
            if (tick == 70)
            {
                isOutOfAttackRange = false;
                lostPlayer = true;
                isPlayerConfirmed = false;
            }
            if (tick == 71)
                lostPlayer = false;
            if (tick == 80)
            {
                searchTimerExpired = true;
                canSeePlayer = false;
            }
            if (tick == 81)
                searchTimerExpired = false;
            if (tick == 100)
                canSeePlayer = true;
            if (tick == 120)
                isPlayerConfirmed = true;
            if (tick == 150)
                isDead = true;

            runner.Tick(0.1f);
            log.Add($"{tick:000} {runner.CurrentState}");
        }

        var expected = new List<string>();
        void Fill(int from, int toExclusive, string state)
        {
            for (int t = from; t < toExclusive; t++)
                expected.Add($"{t:000} {state}");
        }

        Fill(0, 24, "Patrol");
        Fill(24, 30, "Alert");
        Fill(30, 40, "Chase");
        Fill(40, 60, "Attack");
        Fill(60, 70, "Chase");
        Fill(70, 80, "Alert");
        Fill(80, 114, "Patrol");
        Fill(114, 120, "Alert");
        Fill(120, 150, "Chase");
        Fill(150, 200, "Dead");

        Assert.Equal(expected, log);
    }
}
