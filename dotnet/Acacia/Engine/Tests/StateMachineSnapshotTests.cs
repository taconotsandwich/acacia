using System;
using System.Collections.Generic;
using Acacia.Engine.Gameplay;
using Xunit;

namespace Acacia.Engine.Tests;

public class StateMachineSnapshotTests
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

    /// <summary>
    /// 100-tick scripted scenario exercising every documented runtime behavior:
    ///  - a delayed transition whose condition goes false mid-delay (timer reset);
    ///  - a delayed transition whose guard rejects at the delay boundary (timer reset);
    ///  - the same delayed transition firing successfully on a third attempt;
    ///  - a priority tiebreak between two simultaneously-satisfied outgoing transitions;
    ///  - a forced mid-replay transition into Panic;
    ///  - an any-state transition firing from Idle into Panic.
    /// dt = 0.1.
    /// </summary>
    [Fact]
    public void Replay100Tick_FiveStateScenarioWithDelaysAndGuard_MatchesExpectedStateSequence()
    {
        bool wantsToRun = false;
        bool guardReady = false;
        bool runRouteA = false;
        bool runRouteB = false;
        bool panic = false;

        var machine = new TestMachine(m =>
        {
            m.DefineState("Idle");
            m.DefineState("Charge");
            m.DefineState("RunA");
            m.DefineState("RunB");
            m.DefineState("Panic");

            m.DefineTransition("Idle", "Charge",
                delay: 0.5f,
                condition: () => wantsToRun,
                guard: () => guardReady);

            m.DefineTransition("Charge", "RunA",
                priority: -1,
                condition: () => runRouteA && runRouteB);
            m.DefineTransition("Charge", "RunB",
                priority: 0,
                condition: () => runRouteA && runRouteB);

            m.DefineTransition("RunA", "Idle", condition: () => !runRouteA);
            m.DefineTransition("RunB", "Idle", condition: () => !runRouteB);

            m.DefineTransition("*", "Panic", priority: -100, condition: () => panic);
            m.DefineTransition("Panic", "Idle", condition: () => !panic);

            m.SetInitialState("Idle");
        });

        var log = new List<string>();
        for (int tick = 0; tick < 100; tick++)
        {
            if (tick == 1) wantsToRun = true;
            if (tick == 3) wantsToRun = false;
            if (tick == 10) wantsToRun = true;
            if (tick == 20) guardReady = true;
            if (tick == 30) { runRouteA = true; runRouteB = true; }
            if (tick == 40) runRouteA = false;
            if (tick == 41) wantsToRun = false;
            if (tick == 50) { panic = true; machine.ForceTransition("Panic"); }
            if (tick == 60) panic = false;
            if (tick == 75) panic = true;
            if (tick == 85) panic = false;

            machine.Tick(0.1f);
            log.Add($"{tick:000} {machine.CurrentState}");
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

    /// <summary>
    /// 200-tick replay of the spec's five-state enemy FSM (Patrol -> Alert -> Chase ->
    /// Attack -> Dead) with the 1.5s alert delay. Scripted boolean inputs simulate the
    /// player's CanSeePlayer, IsPlayerConfirmed, IsInAttackRange, IsOutOfAttackRange,
    /// LostPlayer, SearchTimerExpired, and IsDead readings over the run, exercising the
    /// full progression including a second Patrol -> Alert cycle. dt = 0.1.
    /// </summary>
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

        var machine = new TestMachine(m =>
        {
            m.DefineState("Patrol");
            m.DefineState("Alert");
            m.DefineState("Chase");
            m.DefineState("Attack");
            m.DefineState("Dead");

            m.DefineTransition("Patrol", "Alert",
                delay: 1.5f,
                condition: () => canSeePlayer,
                guard: () => canSeePlayer);
            m.DefineTransition("Alert", "Chase",
                condition: () => isPlayerConfirmed);
            m.DefineTransition("Alert", "Patrol",
                priority: 10,
                condition: () => searchTimerExpired);
            m.DefineTransition("Chase", "Attack",
                condition: () => isInAttackRange);
            m.DefineTransition("Chase", "Alert",
                priority: -1,
                condition: () => lostPlayer);
            m.DefineTransition("Attack", "Chase",
                condition: () => isOutOfAttackRange);
            m.DefineTransition("*", "Dead",
                priority: -100,
                condition: () => isDead);

            m.SetInitialState("Patrol");
        });

        var log = new List<string>();
        for (int tick = 0; tick < 200; tick++)
        {
            if (tick == 10) canSeePlayer = true;
            if (tick == 30) isPlayerConfirmed = true;
            if (tick == 40) { isInAttackRange = true; isOutOfAttackRange = false; }
            if (tick == 60) { isInAttackRange = false; isOutOfAttackRange = true; }
            if (tick == 70)
            {
                isOutOfAttackRange = false;
                lostPlayer = true;
                isPlayerConfirmed = false;
            }
            if (tick == 71) lostPlayer = false;
            if (tick == 80)
            {
                searchTimerExpired = true;
                canSeePlayer = false;
            }
            if (tick == 81) searchTimerExpired = false;
            if (tick == 100) canSeePlayer = true;
            if (tick == 120) isPlayerConfirmed = true;
            if (tick == 150) isDead = true;

            machine.Tick(0.1f);
            log.Add($"{tick:000} {machine.CurrentState}");
        }

        string[] expected = new[]
        {
            "000 Patrol",
            "001 Patrol",
            "002 Patrol",
            "003 Patrol",
            "004 Patrol",
            "005 Patrol",
            "006 Patrol",
            "007 Patrol",
            "008 Patrol",
            "009 Patrol",
            "010 Patrol",
            "011 Patrol",
            "012 Patrol",
            "013 Patrol",
            "014 Patrol",
            "015 Patrol",
            "016 Patrol",
            "017 Patrol",
            "018 Patrol",
            "019 Patrol",
            "020 Patrol",
            "021 Patrol",
            "022 Patrol",
            "023 Patrol",
            "024 Alert",
            "025 Alert",
            "026 Alert",
            "027 Alert",
            "028 Alert",
            "029 Alert",
            "030 Chase",
            "031 Chase",
            "032 Chase",
            "033 Chase",
            "034 Chase",
            "035 Chase",
            "036 Chase",
            "037 Chase",
            "038 Chase",
            "039 Chase",
            "040 Attack",
            "041 Attack",
            "042 Attack",
            "043 Attack",
            "044 Attack",
            "045 Attack",
            "046 Attack",
            "047 Attack",
            "048 Attack",
            "049 Attack",
            "050 Attack",
            "051 Attack",
            "052 Attack",
            "053 Attack",
            "054 Attack",
            "055 Attack",
            "056 Attack",
            "057 Attack",
            "058 Attack",
            "059 Attack",
            "060 Chase",
            "061 Chase",
            "062 Chase",
            "063 Chase",
            "064 Chase",
            "065 Chase",
            "066 Chase",
            "067 Chase",
            "068 Chase",
            "069 Chase",
            "070 Alert",
            "071 Alert",
            "072 Alert",
            "073 Alert",
            "074 Alert",
            "075 Alert",
            "076 Alert",
            "077 Alert",
            "078 Alert",
            "079 Alert",
            "080 Patrol",
            "081 Patrol",
            "082 Patrol",
            "083 Patrol",
            "084 Patrol",
            "085 Patrol",
            "086 Patrol",
            "087 Patrol",
            "088 Patrol",
            "089 Patrol",
            "090 Patrol",
            "091 Patrol",
            "092 Patrol",
            "093 Patrol",
            "094 Patrol",
            "095 Patrol",
            "096 Patrol",
            "097 Patrol",
            "098 Patrol",
            "099 Patrol",
            "100 Patrol",
            "101 Patrol",
            "102 Patrol",
            "103 Patrol",
            "104 Patrol",
            "105 Patrol",
            "106 Patrol",
            "107 Patrol",
            "108 Patrol",
            "109 Patrol",
            "110 Patrol",
            "111 Patrol",
            "112 Patrol",
            "113 Patrol",
            "114 Alert",
            "115 Alert",
            "116 Alert",
            "117 Alert",
            "118 Alert",
            "119 Alert",
            "120 Chase",
            "121 Chase",
            "122 Chase",
            "123 Chase",
            "124 Chase",
            "125 Chase",
            "126 Chase",
            "127 Chase",
            "128 Chase",
            "129 Chase",
            "130 Chase",
            "131 Chase",
            "132 Chase",
            "133 Chase",
            "134 Chase",
            "135 Chase",
            "136 Chase",
            "137 Chase",
            "138 Chase",
            "139 Chase",
            "140 Chase",
            "141 Chase",
            "142 Chase",
            "143 Chase",
            "144 Chase",
            "145 Chase",
            "146 Chase",
            "147 Chase",
            "148 Chase",
            "149 Chase",
            "150 Dead",
            "151 Dead",
            "152 Dead",
            "153 Dead",
            "154 Dead",
            "155 Dead",
            "156 Dead",
            "157 Dead",
            "158 Dead",
            "159 Dead",
            "160 Dead",
            "161 Dead",
            "162 Dead",
            "163 Dead",
            "164 Dead",
            "165 Dead",
            "166 Dead",
            "167 Dead",
            "168 Dead",
            "169 Dead",
            "170 Dead",
            "171 Dead",
            "172 Dead",
            "173 Dead",
            "174 Dead",
            "175 Dead",
            "176 Dead",
            "177 Dead",
            "178 Dead",
            "179 Dead",
            "180 Dead",
            "181 Dead",
            "182 Dead",
            "183 Dead",
            "184 Dead",
            "185 Dead",
            "186 Dead",
            "187 Dead",
            "188 Dead",
            "189 Dead",
            "190 Dead",
            "191 Dead",
            "192 Dead",
            "193 Dead",
            "194 Dead",
            "195 Dead",
            "196 Dead",
            "197 Dead",
            "198 Dead",
            "199 Dead",
        };

        Assert.Equal(expected, log);
    }
}
