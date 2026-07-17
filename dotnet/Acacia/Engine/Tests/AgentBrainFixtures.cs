
#nullable enable

using System;
using System.Collections.Generic;
using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;
using static Acacia.Engine.Behavior.LayerStatus;

namespace Acacia.Engine.Tests;

// ============================================================================
//  Sample brains
//
//  These exercise the live LeafBindingGenerator (referenced as an analyzer by
//  the test csproj): each partial AgentBrain subclass that declares
//  [Condition]/[Task]/[Action] methods gets an ILeafProvider + LeafCatalog
//  emitted. The test-only managed brain driver binds that provider to the
//  parity oracle. Leaves mutate managed fields / the Scratch blackboard so
//  tests assert on observable state without ticking the native runtime.
// ============================================================================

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

        builder.Fsm("AI", initial: "Idle", root: true)
            .State("Idle", onUpdate: new[] { nameof(TickIdle) })
            .State("Combat", onEnter: new[] { nameof(EnterCombat) }, onExit: new[] { nameof(ExitCombat) }, body: "CombatTree")
            .State("Dead", terminal: Success)
            .Transition("Idle", "Combat", condition: nameof(SeesTarget))
            .Transition(FsmWildcard.AnyState, "Dead", condition: nameof(IsDead));

        builder.Bt("CombatTree")
            .Root(Bt.Sequence(
                Bt.Condition(nameof(AmmoAvailable)),
                Bt.Task(nameof(Attack))));

        return new BehaviorGraphAsset(builder.Build(), targetBrain: typeof(EnemyBrain).FullName);
    }
}

/// <summary>
/// A second, deliberately different brain used for swap and independence tests.
/// Its graph is a flat Patrol &lt;-&gt; Rest FSM.
/// </summary>
public sealed partial class PatrolBrain : AgentBrain
{
    public bool Tired;
    public bool Rested;
    public int PatrolTicks;
    public int RestTicks;

    [Condition]
    public bool IsTired() => Tired;

    [Condition]
    public bool IsRested() => Rested;

    [Action]
    public void Patrol() => PatrolTicks++;

    [Action]
    public void Rest() => RestTicks++;

    public static BehaviorGraphAsset BuildGraph()
    {
        var builder = new GraphBuilder();
        builder.Fsm("AI", initial: "Patrol", root: true)
            .State("Patrol", onUpdate: new[] { nameof(Patrol) })
            .State("Rest", onUpdate: new[] { nameof(Rest) })
            .Transition("Patrol", "Rest", condition: nameof(IsTired))
            .Transition("Rest", "Patrol", condition: nameof(IsRested));
        return new BehaviorGraphAsset(builder.Build(), targetBrain: typeof(PatrolBrain).FullName);
    }
}

/// <summary>Declares the right leaf name with the wrong kind for contract-validation tests.</summary>
public sealed partial class WrongKindBrain : AgentBrain
{
    [Action("Work")]
    public void WorkAction()
    {
    }

    public static BehaviorGraphAsset BuildGraphRequiringTask()
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Bt.Task("Work"));
        return new BehaviorGraphAsset(builder.Build(), targetBrain: typeof(WrongKindBrain).FullName);
    }
}

/// <summary>
/// Drives the deferred-swap-from-inside-a-leaf path. Its graph is a pure
/// behavior-tree (BT root) whose single Task is the <see cref="Work"/> leaf.
/// A BT root ticks its task on the very first frame, which keeps the swap
/// tests free of the FSM "enter on frame 1, body runs from frame 2" subtlety.
/// </summary>
public sealed partial class WorkerBrain : AgentBrain
{
    public int WorkTicks;
    public AssetRef<BehaviorGraphAsset> SwapTo;
    public bool RequestSwap;
    public bool SwapReturn;

    // Captured from inside the leaf to prove the leaf runs against this instance
    // / entity (instance-bound delegates, not a shared static).
    public int LeafInstanceHash;
    public ulong LeafEntityBits;
    public string? LeafType;

    internal Func<AssetRef<BehaviorGraphAsset>, bool>? GraphSwapRequest;

    [Task]
    public LayerStatus Work()
    {
        WorkTicks++;
        LeafInstanceHash = System.Runtime.CompilerServices.RuntimeHelpers.GetHashCode(this);
        LeafEntityBits = Entity.Inner.Bits;
        LeafType = GetType().Name;

        if (RequestSwap)
        {
            RequestSwap = false;
            SwapReturn = GraphSwapRequest?.Invoke(SwapTo)
                ?? throw new InvalidOperationException("No managed brain driver is registered.");
        }

        return Success;
    }

    public static BehaviorGraphAsset BuildGraph()
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Bt.Task(nameof(Work)));
        return new BehaviorGraphAsset(builder.Build());
    }
}

/// <summary>
/// A plain managed marker component used to exercise the inherited ECS accessors
/// (<c>Get&lt;T&gt;()</c>/<c>TryGet&lt;T&gt;()</c>) from a test. It is a normal
/// <see cref="Component"/>; the accessors route through the node component
/// registry, whose first step probes the native entity layer.
/// </summary>
public sealed class BrainMarker : Component
{
}

// ============================================================================
//  Test helpers
// ============================================================================

internal static class BrainTestHarness
{
    private static ulong _nextEntity = 0x0000_0001_0000_1000UL;

    internal static ManagedBrainDriver<T> Drive<T>(
        BehaviorGraphAsset graph,
        out AssetRef<BehaviorGraphAsset> graphRef)
        where T : AgentBrain, new()
    {
        graphRef = CacheAsset(graph);
        return Drive(CreateBrain<T>(), graphRef);
    }

    internal static ManagedBrainDriver<T> Drive<T>(AssetRef<BehaviorGraphAsset> graphRef)
        where T : AgentBrain, new()
    {
        return Drive(CreateBrain<T>(), graphRef);
    }

    internal static ManagedBrainDriver<T> Drive<T>(
        T brain,
        BehaviorGraphAsset graph,
        out AssetRef<BehaviorGraphAsset> graphRef)
        where T : AgentBrain
    {
        graphRef = CacheAsset(graph);
        return Drive(brain, graphRef);
    }

    internal static ManagedBrainDriver<T> Drive<T>(
        T brain,
        AssetRef<BehaviorGraphAsset> graphRef)
        where T : AgentBrain
    {
        var driver = new ManagedBrainDriver<T>(brain, graphRef, LoadAsset(graphRef));
        if (brain is WorkerBrain worker)
        {
            worker.GraphSwapRequest = graph => driver.SetGraph(graph);
        }

        return driver;
    }

    internal static T CreateBrain<T>()
        where T : AgentBrain, new()
    {
        var bits = unchecked(_nextEntity++);
        var entity = new Entity { Bits = bits };
        return new T
        {
            Entity = new EntityRef(entity),
        };
    }

    internal static AssetRef<BehaviorGraphAsset> CacheAsset(BehaviorGraphAsset asset)
    {
        var id = AssetId.New();
        DataBridge.CacheManaged(id, asset);
        return AssetRef<BehaviorGraphAsset>.From(id);
    }

    internal static BehaviorGraphAsset LoadAsset(AssetRef<BehaviorGraphAsset> graph)
    {
        return DataBridge.GetCached(graph.Id) as BehaviorGraphAsset
            ?? throw new InvalidOperationException($"Behavior graph asset '{graph}' is not cached.");
    }

    internal static LeafTable BindAndValidate(AgentBrain brain, BehaviorGraphAsset asset)
    {
        var table = new LeafTable();
        if (brain is ILeafProvider provider)
        {
            provider.BindLeaves(table);
        }

        List<LeafRequirement>? missing = null;
        foreach (var requirement in asset.RequiredLeaves)
        {
            if (!table.Contains(requirement.Name, requirement.Kind))
            {
                (missing ??= new List<LeafRequirement>()).Add(requirement);
            }
        }

        if (missing is not null)
        {
            throw new BehaviorContractException(brain.GetType(), asset, missing);
        }

        if (asset.TargetBrain is { Length: > 0 } targetBrain
            && !string.Equals(targetBrain, brain.GetType().FullName, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"Behavior graph authored for '{targetBrain}' cannot be assigned to brain '{brain.GetType().FullName}'.");
        }

        return table;
    }
}
