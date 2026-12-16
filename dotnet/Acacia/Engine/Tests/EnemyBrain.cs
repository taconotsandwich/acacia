#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;
using static Acacia.Engine.Behavior.LayerStatus;

namespace Acacia.Engine.Tests;

/// <summary>
/// The design's worked example: an Idle -> Combat -> Dead FSM whose Combat state
/// runs a behavior-tree body. All decision inputs are plain managed fields so a
/// test can script the scenario deterministically.
/// </summary>
public sealed partial class EnemyBrain : AgentBrain
{
    // Scripted decision inputs (set by the test between ticks).
    public bool SeesEnemy;
    public bool Dead;
    public bool HasAmmo = true;

    // Observable side effects.
    public int CombatEnters;
    public int CombatExits;
    public int AttackTicks;
    public int IdleUpdates;

    // Blackboard scratch key.
    public const string AttackCountKey = "attackCount";

    [Condition]
    public bool SeesTarget() => SeesEnemy;

    [Condition]
    public bool IsDead() => Dead;

    [Condition]
    public bool AmmoAvailable() => HasAmmo;

    [Action]
    public void EnterCombat() => CombatEnters++;

    [Action]
    public void ExitCombat() => CombatExits++;

    [Action]
    public void TickIdle() => IdleUpdates++;

    [Task]
    public LayerStatus Attack()
    {
        AttackTicks++;
        // Demonstrate the blackboard: accumulate a count across ticks.
        Scratch.Set(AttackCountKey, Scratch.GetOrDefault<int>(AttackCountKey) + 1);
        return Success;
    }

    /// <summary>Surfaces the blackboard-accumulated attack count for assertions (Scratch is protected).</summary>
    public int ScratchAttackCount => Scratch.GetOrDefault<int>(AttackCountKey);

    /// <summary>Builds the worked-example graph as an in-memory asset.</summary>
    public static BehaviorGraphAsset BuildGraph()
    {
        var builder = new GraphBuilder();

        builder
            .Fsm("AI", initial: "Idle", root: true)
            .State("Idle", onUpdate: new[] { nameof(TickIdle) })
            .State(
                "Combat",
                onEnter: new[] { nameof(EnterCombat) },
                onExit: new[] { nameof(ExitCombat) },
                body: "CombatTree"
            )
            .State("Dead", terminal: Success)
            .Transition("Idle", "Combat", condition: nameof(SeesTarget))
            .Transition(FsmWildcard.AnyState, "Dead", condition: nameof(IsDead));

        builder.Bt("CombatTree").Root(Bt.Sequence(Bt.Condition(nameof(AmmoAvailable)), Bt.Task(nameof(Attack))));

        return new BehaviorGraphAsset(builder.Build(), targetBrain: typeof(EnemyBrain).FullName);
    }
}
