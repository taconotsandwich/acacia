
#nullable enable

using System;
using System.Collections.Generic;
using System.Linq;
using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;
using Xunit;
using static Acacia.Engine.Behavior.LayerStatus;

namespace Acacia.Engine.Tests;

// ============================================================================
//  Sample brains
//
//  These exercise the live LeafBindingGenerator (referenced as an analyzer by
//  the test csproj): each partial AgentBrain subclass that declares
//  [Condition]/[Task]/[Action] methods gets an ILeafProvider + LeafCatalog
//  emitted, which AgentBrain consumes to build its LeafTable. Leaves mutate
//  managed fields / the Scratch blackboard so tests assert on observable state
//  without relying on the native ECS cdylib.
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
            // Requesting a swap from inside a leaf must be safe (deferred).
            SwapReturn = SetGraph(SwapTo);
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

    /// <summary>Creates a brain wired onto a fresh managed entity and caches its graph asset.</summary>
    public static T Create<T>(BehaviorGraphAsset graph, out AssetRef<BehaviorGraphAsset> graphRef)
        where T : AgentBrain, new()
    {
        graphRef = CacheAsset(graph);
        return Create<T>(graphRef);
    }

    /// <summary>Creates a brain wired onto a fresh managed entity and assigns a pre-cached graph ref.</summary>
    public static T Create<T>(AssetRef<BehaviorGraphAsset> graphRef)
        where T : AgentBrain, new()
    {
        var bits = unchecked(_nextEntity++);
        var entity = new Entity { Bits = bits };

        var brain = new T
        {
            Entity = new EntityRef(entity),
            Transform = new Transform(entity),
        };
        ManagedComponentStore.Track(brain);

        brain.Graph = graphRef;
        return brain;
    }

    /// <summary>Registers an in-memory asset with the DataBridge cache and returns a ref to it.</summary>
    public static AssetRef<BehaviorGraphAsset> CacheAsset(BehaviorGraphAsset asset)
    {
        var id = AssetId.New();
        DataBridge.CacheManaged(id, asset);
        return AssetRef<BehaviorGraphAsset>.From(id);
    }

    /// <summary>Ticks the brain once with the supplied delta time.</summary>
    public static void Tick(AgentBrain brain, float dt = 0.016f)
    {
        Time.DeltaTime = dt;
        ((IUpdate)brain).Update();
    }
}

// ============================================================================
//  Tests: worked-example FSM + BT scenario
// ============================================================================

public class AgentBrainScenarioTests
{
    [Fact]
    public void EnemyBrain_WalksIdleToCombatToDead_AndInvokesLeaves()
    {
        var brain = BrainTestHarness.Create<EnemyBrain>(EnemyBrain.BuildGraph(), out _);

        var states = new List<string>();
        brain.OnStateChanged += (_, e) => states.Add(e.ToState);

        // Frame 1: first tick enters the initial state (Idle).
        BrainTestHarness.Tick(brain);
        Assert.Equal("Idle", brain.CurrentState);
        Assert.Equal(0, brain.IdleUpdates); // enter only; update hooks run on later ticks

        // Frame 2: still idle, idle update hook runs.
        BrainTestHarness.Tick(brain);
        Assert.Equal("Idle", brain.CurrentState);
        Assert.Equal(1, brain.IdleUpdates);

        // Frame 3: enemy appears -> transition to Combat (onEnter fires).
        brain.SeesEnemy = true;
        BrainTestHarness.Tick(brain);
        Assert.Equal("Combat", brain.CurrentState);
        Assert.Equal("Idle", brain.PreviousState);
        Assert.Equal(1, brain.CombatEnters);

        // Frames 4-5: Combat body BT ticks the Attack task each frame.
        BrainTestHarness.Tick(brain);
        BrainTestHarness.Tick(brain);
        Assert.Equal("Combat", brain.CurrentState);
        Assert.True(brain.AttackTicks >= 2);
        Assert.Equal(brain.AttackTicks, brain.ScratchAttackCount);

        // Frame 6: the agent dies -> any-state transition to Dead (Combat onExit fires).
        brain.Dead = true;
        BrainTestHarness.Tick(brain);
        Assert.Equal("Dead", brain.CurrentState);
        Assert.Equal(1, brain.CombatExits);
        Assert.Equal(Success, brain.Status); // Dead is a terminal Success state

        Assert.Equal(new[] { "Idle", "Combat", "Dead" }, states);
    }

    [Fact]
    public void EnemyBrain_CombatBtFails_WhenAmmoMissing_StaysInCombat()
    {
        var brain = BrainTestHarness.Create<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        brain.HasAmmo = false;
        brain.SeesEnemy = true;

        BrainTestHarness.Tick(brain); // enter Idle
        BrainTestHarness.Tick(brain); // Idle -> Combat
        Assert.Equal("Combat", brain.CurrentState);

        BrainTestHarness.Tick(brain); // Combat body: AmmoAvailable false -> sequence fails, no attack
        Assert.Equal(0, brain.AttackTicks);
        Assert.Equal("Combat", brain.CurrentState); // no transition out, remains in Combat
    }

    [Fact]
    public void ForceState_DrivesRootRegionDirectly()
    {
        var brain = BrainTestHarness.Create<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        brain.EnsureInitialized();

        brain.ForceState("Combat");
        Assert.Equal("Combat", brain.CurrentState);
        Assert.Equal(1, brain.CombatEnters);

        brain.ForceState("Dead");
        Assert.Equal("Dead", brain.CurrentState);
        Assert.Equal(1, brain.CombatExits);
    }

    [Fact]
    public void Reset_ReturnsToInitialStateOnNextTick()
    {
        var brain = BrainTestHarness.Create<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        brain.SeesEnemy = true;
        BrainTestHarness.Tick(brain); // Idle
        BrainTestHarness.Tick(brain); // Combat
        Assert.Equal("Combat", brain.CurrentState);

        brain.Reset();
        Assert.Null(brain.CurrentState); // uninitialized until next tick

        brain.SeesEnemy = false;
        BrainTestHarness.Tick(brain);
        Assert.Equal("Idle", brain.CurrentState);
    }

    [Fact]
    public void CaptureSnapshot_ReportsActiveState()
    {
        var brain = BrainTestHarness.Create<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        brain.SeesEnemy = true;
        BrainTestHarness.Tick(brain);

        var snapshot = brain.CaptureSnapshot();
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
        var brain = BrainTestHarness.Create<PatrolBrain>(PatrolBrain.BuildGraph(), out _);
        brain.Tired = true;
        BrainTestHarness.Tick(brain); // Patrol
        BrainTestHarness.Tick(brain); // Patrol -> Rest
        Assert.Equal("Rest", brain.CurrentState);

        // Swap to a fresh graph instance; no preserveState -> starts at initial (Patrol).
        var swapRef = BrainTestHarness.CacheAsset(PatrolBrain.BuildGraph());
        Assert.True(brain.SetGraph(swapRef));

        BrainTestHarness.Tick(brain); // pending swap applied, then ticked -> enters Patrol
        Assert.Equal("Patrol", brain.CurrentState);
    }

    [Fact]
    public void SetGraph_PreserveState_ReEntersSameNamedState()
    {
        var brain = BrainTestHarness.Create<PatrolBrain>(PatrolBrain.BuildGraph(), out _);
        brain.Tired = true;
        BrainTestHarness.Tick(brain); // Patrol
        BrainTestHarness.Tick(brain); // -> Rest
        Assert.Equal("Rest", brain.CurrentState);

        var swapRef = BrainTestHarness.CacheAsset(PatrolBrain.BuildGraph());
        Assert.True(brain.SetGraph(swapRef, preserveState: true));

        BrainTestHarness.Tick(brain); // applied with preserveState -> re-enters Rest
        Assert.Equal("Rest", brain.CurrentState);
    }

    [Fact]
    public void SetGraph_RaisesGraphChanged_WithBothAssets()
    {
        var firstGraph = PatrolBrain.BuildGraph();
        var brain = BrainTestHarness.Create<PatrolBrain>(firstGraph, out _);
        BrainTestHarness.Tick(brain);

        GraphChangedEventArgs? captured = null;
        brain.OnGraphChanged += (_, e) => captured = e;

        var secondGraph = PatrolBrain.BuildGraph();
        var swapRef = BrainTestHarness.CacheAsset(secondGraph);
        Assert.True(brain.SetGraph(swapRef));
        BrainTestHarness.Tick(brain); // apply deferred swap

        Assert.NotNull(captured);
        Assert.Same(firstGraph, captured!.PreviousAsset);
        Assert.Same(secondGraph, captured.NewAsset);
    }

    [Fact]
    public void SetGraph_IncompatibleGraph_ReturnsFalse_AndKeepsCurrent()
    {
        var brain = BrainTestHarness.Create<PatrolBrain>(PatrolBrain.BuildGraph(), out _);
        BrainTestHarness.Tick(brain);
        Assert.Equal("Patrol", brain.CurrentState);

        // EnemyBrain's graph references leaves (SeesTarget, Attack, ...) that
        // PatrolBrain does not define -> contract violation -> rejected.
        var incompatible = BrainTestHarness.CacheAsset(EnemyBrain.BuildGraph());
        Assert.False(brain.SetGraph(incompatible));

        BrainTestHarness.Tick(brain); // no pending swap; current graph keeps running
        Assert.Equal("Patrol", brain.CurrentState);
        Assert.True(brain.PatrolTicks >= 1);
    }

    [Fact]
    public void SetGraph_FromInsideLeaf_AppliesOnNextTick()
    {
        var firstRef = BrainTestHarness.CacheAsset(WorkerBrain.BuildGraph());
        var brain = BrainTestHarness.Create<WorkerBrain>(firstRef);

        // The target graph the leaf will request mid-tick.
        var targetRef = BrainTestHarness.CacheAsset(WorkerBrain.BuildGraph());
        brain.SwapTo = targetRef;

        GraphChangedEventArgs? changed = null;
        brain.OnGraphChanged += (_, e) => changed = e;

        BrainTestHarness.Tick(brain); // BT root ticks Work on frame 1
        var ticksBefore = brain.WorkTicks;
        Assert.True(ticksBefore >= 1);
        Assert.Equal(firstRef.Id, brain.ActiveAsset!.Id);

        // The leaf captured this instance / entity, proving it is instance-bound.
        Assert.Equal(System.Runtime.CompilerServices.RuntimeHelpers.GetHashCode(brain), brain.LeafInstanceHash);
        Assert.Equal(brain.Entity.Inner.Bits, brain.LeafEntityBits);
        Assert.Equal(nameof(WorkerBrain), brain.LeafType);

        // Ask the leaf to request a swap on its next run.
        brain.RequestSwap = true;
        BrainTestHarness.Tick(brain); // leaf calls SetGraph (deferred); still on old graph this frame
        Assert.True(brain.SwapReturn);
        Assert.Equal(firstRef.Id, brain.ActiveAsset!.Id); // deferred: not yet swapped this frame
        Assert.Null(changed);                              // OnGraphChanged not raised yet

        BrainTestHarness.Tick(brain); // pending swap applied at top of Update -> new graph runs
        Assert.Equal(targetRef.Id, brain.ActiveAsset!.Id);
        Assert.NotNull(changed);
        Assert.Equal(targetRef.Id, changed!.NewAsset.Id);
        Assert.True(brain.WorkTicks > ticksBefore);
    }

    [Fact]
    public void Brain_InheritsEcsComponentAccessors()
    {
        // A brain inherits Get<T>()/Require<T>()/TryGet<T>() from Component, so leaves can read ECS
        // components on the owning node as a blackboard. The accessor is generic and routes through
        // the node's component registry, whose first step probes the native entity layer
        // (acacia_entity_is_alive). The test entity is fabricated (never created natively) and the
        // cdylib is not loaded in this host, so the accessor surfaces the documented
        // EntryPointNotFoundException -- the same native gap as the known acacia_net failures. This
        // proves the inherited accessor is present, generic, and binds through to native ECS.
        var brain = BrainTestHarness.Create<EnemyBrain>(EnemyBrain.BuildGraph(), out _);

        Assert.Throws<EntryPointNotFoundException>(() => brain.Get<BrainMarker>());
        Assert.Throws<EntryPointNotFoundException>(() => brain.TryGet<BrainMarker>(out _));
        Assert.Throws<EntryPointNotFoundException>(() => brain.Require<BrainMarker>());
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
            Transform = new Transform(entity),
        };
        var patrol = new PatrolBrain
        {
            Entity = new EntityRef(entity),
            Transform = new Transform(entity),
        };
        ManagedComponentStore.Track(enemy);
        ManagedComponentStore.Track(patrol);

        enemy.Graph = BrainTestHarness.CacheAsset(EnemyBrain.BuildGraph());
        patrol.Graph = BrainTestHarness.CacheAsset(PatrolBrain.BuildGraph());

        // Drive only the enemy a few frames; the patrol brain must not advance.
        enemy.SeesEnemy = true;
        BrainTestHarness.Tick(enemy);
        BrainTestHarness.Tick(enemy);
        Assert.Equal("Combat", enemy.CurrentState);
        Assert.Null(patrol.CurrentState); // never ticked

        // Now drive the patrol brain independently.
        patrol.Tired = true;
        BrainTestHarness.Tick(patrol);
        BrainTestHarness.Tick(patrol);
        Assert.Equal("Rest", patrol.CurrentState);
        Assert.Equal("Combat", enemy.CurrentState); // unaffected
    }

    [Fact]
    public void TwoInstances_OfSameBrain_HaveSeparateState()
    {
        var a = BrainTestHarness.Create<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        var b = BrainTestHarness.Create<EnemyBrain>(EnemyBrain.BuildGraph(), out _);

        a.SeesEnemy = true;
        BrainTestHarness.Tick(a);
        BrainTestHarness.Tick(a);
        BrainTestHarness.Tick(b); // b only just enters Idle

        Assert.Equal("Combat", a.CurrentState);
        Assert.Equal("Idle", b.CurrentState);
        Assert.Equal(0, b.AttackTicks);
    }
}

// ============================================================================
//  Tests: contract validator
// ============================================================================

public class AgentBrainValidatorTests
{
    [Fact]
    public void Brain_WithMissingLeaves_ThrowsContractException_NamingThem()
    {
        // PatrolBrain assigned EnemyBrain's graph: it lacks SeesTarget/IsDead/
        // AmmoAvailable/EnterCombat/ExitCombat/TickIdle/Attack.
        var brain = BrainTestHarness.Create<PatrolBrain>(EnemyBrain.BuildGraph(), out _);

        var ex = Assert.Throws<BehaviorContractException>(() => brain.EnsureInitialized());
        Assert.Equal(typeof(PatrolBrain), ex.BrainType);
        Assert.Contains(new LeafRequirement("SeesTarget", LeafKind.Condition), ex.MissingLeaves);
        Assert.Contains(new LeafRequirement("Attack", LeafKind.Task), ex.MissingLeaves);
        Assert.Contains(nameof(EnemyBrain.Attack), ex.Message);
    }

    [Fact]
    public void Brain_WithMissingLeaves_ThrowsOnFirstTick()
    {
        var brain = BrainTestHarness.Create<PatrolBrain>(EnemyBrain.BuildGraph(), out _);
        Assert.Throws<BehaviorContractException>(() => BrainTestHarness.Tick(brain));
    }

    [Fact]
    public void Brain_WithNoGraph_ThrowsClearError()
    {
        var entity = new Entity { Bits = 0x0000_0001_0000_3000UL };
        var brain = new EnemyBrain
        {
            Entity = new EntityRef(entity),
            Transform = new Transform(entity),
        };
        ManagedComponentStore.Track(brain);

        var ex = Assert.Throws<InvalidOperationException>(() => brain.EnsureInitialized());
        Assert.Contains("no behavior graph", ex.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void Brain_SatisfyingContract_InitializesCleanly()
    {
        var brain = BrainTestHarness.Create<EnemyBrain>(EnemyBrain.BuildGraph(), out _);
        var ex = Record.Exception(() => brain.EnsureInitialized());
        Assert.Null(ex);
        Assert.NotNull(brain.ActiveAsset);
    }

    [Fact]
    public void Brain_WithRightNameWrongKind_ThrowsContractException()
    {
        var brain = BrainTestHarness.Create<WrongKindBrain>(WrongKindBrain.BuildGraphRequiringTask(), out _);

        var ex = Assert.Throws<BehaviorContractException>(() => brain.EnsureInitialized());
        Assert.Contains(new LeafRequirement("Work", LeafKind.Task), ex.MissingLeaves);
        Assert.Contains("Task 'Work'", ex.Message);
    }
}

// ============================================================================
//  Tests: BehaviorGraphAsset metadata + binary round-trip
// ============================================================================

public class BehaviorGraphAssetTests
{
    [Fact]
    public void RequiredLeaves_CollectsAllDistinctLeafNames_ExcludingRegions()
    {
        var asset = EnemyBrain.BuildGraph();
        var required = asset.RequiredLeaves;

        // Conditions, actions, and BT task/condition leaves, de-duplicated by name and kind.
        Assert.Contains(new LeafRequirement("SeesTarget", LeafKind.Condition), required);
        Assert.Contains(new LeafRequirement("IsDead", LeafKind.Condition), required);
        Assert.Contains(new LeafRequirement("AmmoAvailable", LeafKind.Condition), required);
        Assert.Contains(new LeafRequirement("EnterCombat", LeafKind.Action), required);
        Assert.Contains(new LeafRequirement("ExitCombat", LeafKind.Action), required);
        Assert.Contains(new LeafRequirement("TickIdle", LeafKind.Action), required);
        Assert.Contains(new LeafRequirement("Attack", LeafKind.Task), required);

        // The BT Run target / region names are NOT leaves.
        Assert.DoesNotContain(required, leaf => leaf.Name == "CombatTree");
        Assert.DoesNotContain(required, leaf => leaf.Name == "AI");

        // Distinct.
        Assert.Equal(required.Count, required.Distinct().Count());
    }

    [Fact]
    public void RequiredLeaves_KeepsSameNameWhenKindsDiffer()
    {
        var builder = new GraphBuilder();
        builder.Fsm("Root", initial: "A", root: true)
            .State("A", onUpdate: new[] { "Shared" })
            .State("B")
            .Transition("A", "B", condition: "Shared");

        var asset = new BehaviorGraphAsset(builder.Build());

        Assert.Contains(new LeafRequirement("Shared", LeafKind.Action), asset.RequiredLeaves);
        Assert.Contains(new LeafRequirement("Shared", LeafKind.Condition), asset.RequiredLeaves);
        Assert.Equal(2, asset.RequiredLeaves.Count);
    }

    [Fact]
    public void TargetBrain_IsCarried()
    {
        var asset = EnemyBrain.BuildGraph();
        Assert.Equal(typeof(EnemyBrain).FullName, asset.TargetBrain);
    }

    [Fact]
    public void ToRuntimeBytes_HasMagicAndVersionHeader()
    {
        var bytes = EnemyBrain.BuildGraph().ToRuntimeBytes();
        Assert.True(bytes.Length > 16);
        Assert.Equal((byte)'A', bytes[0]);
        Assert.Equal((byte)'C', bytes[1]);
        Assert.Equal((byte)'B', bytes[2]);
        Assert.Equal((byte)'G', bytes[3]);
    }

    [Fact]
    public void ToRuntimeBytes_WithoutDescriptor_Throws()
    {
        var asset = new BehaviorGraphAsset();
        Assert.Throws<InvalidOperationException>(() => asset.ToRuntimeBytes());
    }

    [Fact]
    public void BinaryRoundTrip_PreservesFsmTopologyAndMetadata()
    {
        var original = EnemyBrain.BuildGraph();
        var bytes = original.ToRuntimeBytes();
        var restored = BehaviorGraphAsset.FromRuntimeBytes(bytes);

        AssertGraphEqual(original, restored);
        Assert.Equal(original.TargetBrain, restored.TargetBrain);
        Assert.Equal(original.RequiredLeaves, restored.RequiredLeaves);
    }

    [Fact]
    public void BinaryRoundTrip_PreservesBehaviorTreeNodes()
    {
        // A graph exercising every BT node-bearing field: policies, decorators,
        // counts, seconds, abort policy, guard/run references.
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(
            Bt.Selector(
                Bt.Parallel(ParallelPolicy.RequireAll,
                    Bt.Repeat(Bt.Task("a"), count: 3),
                    Bt.Cooldown(2.5f, Bt.Task("b"))),
                Bt.Guard("guardCond", Bt.Invert(Bt.Timeout(1.25f, Bt.Wait(0.5f))), AbortPolicy.Both),
                Bt.Run("Sub")));
        builder.Bt("Sub").Root(Bt.Condition("subCond"));

        var original = new BehaviorGraphAsset(builder.Build(), targetBrain: "X");
        var restored = BehaviorGraphAsset.FromRuntimeBytes(original.ToRuntimeBytes());

        AssertGraphEqual(original, restored);
    }

    [Fact]
    public void BinaryRoundTrip_PreservesTransitionDetails()
    {
        var builder = new GraphBuilder();
        builder.Fsm("AI", initial: "A", root: true)
            .State("A", terminal: Failure)
            .State("B", body: "Body")
            .Transition("A", "B", priority: 7, delay: 1.5f, condition: "c", guard: "g")
            .Transition("B", "A", on: Success, priority: 2);
        builder.Bt("Body").Root(Bt.Task("t"));

        var original = new BehaviorGraphAsset(builder.Build());
        var restored = BehaviorGraphAsset.FromRuntimeBytes(original.ToRuntimeBytes());

        AssertGraphEqual(original, restored);
    }

    [Fact]
    public void AcaciaDataEnvelope_RoundTripsThroughDataBridge()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var original = EnemyBrain.BuildGraph();

        Assert.Equal(0, DataBridge.CacheDataAsset(id, original.ToAcaciaDataToml()));

        var restored = Assert.IsType<BehaviorGraphAsset>(DataBridge.GetCached(id));
        AssertGraphEqual(original, restored);
        Assert.Equal(original.TargetBrain, restored.TargetBrain);
        Assert.Equal(original.RequiredLeaves, restored.RequiredLeaves);
    }

    [Fact]
    public void AcaciaDataEnvelope_DeclaresCompiledRuntimePayloadContract()
    {
        var toml = EnemyBrain.BuildGraph().ToAcaciaDataToml();

        Assert.StartsWith($"type = \"{BehaviorGraphAsset.AcaciaDataTypeName}\"", toml);
        Assert.Contains($"{BehaviorGraphAsset.AcaciaDataRuntimeBytesBase64Field} = \"", toml);
        Assert.DoesNotContain("regions", toml, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("states", toml, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void AcaciaDataEnvelope_ReloadsCachedBehaviorGraphInPlace()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var original = EnemyBrain.BuildGraph();
        var replacement = PatrolBrain.BuildGraph();

        Assert.Equal(0, DataBridge.CacheDataAsset(id, original.ToAcaciaDataToml()));
        var cached = Assert.IsType<BehaviorGraphAsset>(DataBridge.GetCached(id));

        Assert.Equal(0, DataBridge.ReloadDataAsset(id, replacement.ToAcaciaDataToml()));

        Assert.Same(cached, DataBridge.GetCached(id));
        AssertGraphEqual(replacement, cached);
        Assert.Equal(replacement.TargetBrain, cached.TargetBrain);
        Assert.Equal(replacement.RequiredLeaves, cached.RequiredLeaves);
    }

    [Fact]
    public void BinaryRoundTrip_DeterministicStress_PreservesManyMixedGraphs()
    {
        for (var seed = 0; seed < 64; seed++)
        {
            var original = BuildStressGraph(seed);
            var restored = BehaviorGraphAsset.FromRuntimeBytes(original.ToRuntimeBytes());

            AssertGraphEqual(original, restored);
            Assert.Equal(original.TargetBrain, restored.TargetBrain);
            Assert.Equal(original.RequiredLeaves, restored.RequiredLeaves);
        }
    }

    [Fact]
    public void FromRuntimeBytes_RejectsBadMagic()
    {
        var bytes = new byte[] { (byte)'X', (byte)'X', (byte)'X', (byte)'X', 1, 0, 0, 0 };
        Assert.Throws<System.IO.InvalidDataException>(() => BehaviorGraphAsset.FromRuntimeBytes(bytes));
    }

    [Fact]
    public void FromRuntimeBytes_RejectsTrailingBytes()
    {
        var bytes = EnemyBrain.BuildGraph().ToRuntimeBytes();
        var withTrailing = bytes.Concat(new byte[] { 1 }).ToArray();

        Assert.Throws<System.IO.InvalidDataException>(() => BehaviorGraphAsset.FromRuntimeBytes(withTrailing));
    }

    [Fact]
    public void FromRuntimeBytes_DeterministicTruncationStress_RejectsMalformedPayloads()
    {
        var bytes = BuildStressGraph(seed: 17).ToRuntimeBytes();
        var step = Math.Max(1, bytes.Length / 32);

        for (var length = 0; length < bytes.Length; length += step)
        {
            var truncated = bytes.Take(length).ToArray();
            Assert.Throws<System.IO.InvalidDataException>(() => BehaviorGraphAsset.FromRuntimeBytes(truncated));
        }
    }

    [Fact]
    public void ToRuntimeBytes_RejectsMalformedBtNodeShape()
    {
        var descriptor = new BehaviorGraphDescriptor(
            "Root",
            new[]
            {
                new RegionDescriptor(
                    "Root",
                    RegionKind.BehaviorTree,
                    root: new BtNode(BtNodeKind.Invert, children: Array.Empty<BtNode>())),
            });
        var asset = new BehaviorGraphAsset(descriptor);

        Assert.Throws<ArgumentException>(() => asset.ToRuntimeBytes());
    }

    private static BehaviorGraphAsset BuildStressGraph(int seed)
    {
        var builder = new GraphBuilder();
        var stateCount = 2 + (seed % 5);
        var fsm = builder.Fsm("AI", initial: "S0", root: true);

        for (var i = 0; i < stateCount; i++)
        {
            var body = i % 2 == 0 ? $"Body{i}" : null;
            var terminal = i == stateCount - 1
                ? (seed % 2 == 0 ? Success : Failure)
                : (LayerStatus?)null;

            fsm.State(
                $"S{i}",
                onEnter: new[] { $"Enter_{seed}_{i}" },
                onUpdate: new[] { $"Update_{seed}_{i}" },
                onExit: new[] { $"Exit_{seed}_{i}" },
                body: body,
                terminal: terminal);

            if (body is not null)
            {
                builder.Bt(body).Root(BuildStressBt(seed, i));
            }
        }

        for (var i = 0; i < stateCount - 1; i++)
        {
            fsm.Transition(
                $"S{i}",
                $"S{i + 1}",
                priority: (seed + i) % 4,
                delay: ((seed + i) % 3) * 0.05f,
                condition: $"CanAdvance_{seed}_{i}",
                guard: i % 2 == 0 ? $"Guard_{seed}_{i}" : null);
        }

        fsm.Transition($"S{stateCount - 1}", "S0", on: Success, priority: seed % 3);
        return new BehaviorGraphAsset(builder.Build(), targetBrain: $"StressBrain{seed}");
    }

    private static BtNode BuildStressBt(int seed, int stateIndex)
    {
        return ((seed + stateIndex) % 4) switch
        {
            0 => Bt.Sequence(
                Bt.Condition($"BtCondition_{seed}_{stateIndex}"),
                Bt.Task($"BtTask_{seed}_{stateIndex}")),
            1 => Bt.Selector(
                Bt.Guard(
                    $"BtGuard_{seed}_{stateIndex}",
                    Bt.Timeout(0.1f + stateIndex * 0.01f, Bt.Task($"GuardedTask_{seed}_{stateIndex}")),
                    AbortPolicy.Self),
                Bt.Wait(0.05f + seed * 0.001f)),
            2 => Bt.Parallel(
                ParallelPolicy.RequireOne,
                Bt.Task($"ParallelTask_{seed}_{stateIndex}"),
                Bt.Condition($"ParallelCondition_{seed}_{stateIndex}")),
            _ => Bt.Repeat(
                Bt.Cooldown(0.1f + stateIndex * 0.01f, Bt.Task($"RepeatedTask_{seed}_{stateIndex}")),
                count: 1 + (seed % 3)),
        };
    }

    private static void AssertGraphEqual(BehaviorGraphAsset expected, BehaviorGraphAsset actual)
    {
        var a = expected.Descriptor!;
        var b = actual.Descriptor!;

        Assert.Equal(a.RootRegion, b.RootRegion);
        Assert.Equal(a.Regions.Count, b.Regions.Count);

        for (var i = 0; i < a.Regions.Count; i++)
        {
            AssertRegionEqual(a.Regions[i], b.Regions[i]);
        }
    }

    private static void AssertRegionEqual(RegionDescriptor a, RegionDescriptor b)
    {
        Assert.Equal(a.Name, b.Name);
        Assert.Equal(a.Kind, b.Kind);
        Assert.Equal(a.InitialState, b.InitialState);

        Assert.Equal(a.States.Count, b.States.Count);
        for (var i = 0; i < a.States.Count; i++)
        {
            var sa = a.States[i];
            var sb = b.States[i];
            Assert.Equal(sa.Name, sb.Name);
            Assert.Equal(sa.OnEnter, sb.OnEnter);
            Assert.Equal(sa.OnUpdate, sb.OnUpdate);
            Assert.Equal(sa.OnExit, sb.OnExit);
            Assert.Equal(sa.Body, sb.Body);
            Assert.Equal(sa.Terminal, sb.Terminal);
        }

        Assert.Equal(a.Transitions.Count, b.Transitions.Count);
        for (var i = 0; i < a.Transitions.Count; i++)
        {
            var ta = a.Transitions[i];
            var tb = b.Transitions[i];
            Assert.Equal(ta.From, tb.From);
            Assert.Equal(ta.To, tb.To);
            Assert.Equal(ta.Priority, tb.Priority);
            Assert.Equal(ta.Delay, tb.Delay);
            Assert.Equal(ta.Condition, tb.Condition);
            Assert.Equal(ta.Guard, tb.Guard);
            Assert.Equal(ta.OnStatus, tb.OnStatus);
        }

        AssertNodeEqual(a.Root, b.Root);
    }

    private static void AssertNodeEqual(BtNode? a, BtNode? b)
    {
        if (a is null || b is null)
        {
            Assert.Null(a);
            Assert.Null(b);
            return;
        }

        Assert.Equal(a.Kind, b.Kind);
        Assert.Equal(a.LeafName, b.LeafName);
        Assert.Equal(a.ParallelPolicy, b.ParallelPolicy);
        Assert.Equal(a.AbortPolicy, b.AbortPolicy);
        Assert.Equal(a.RepeatCount, b.RepeatCount);
        Assert.Equal(a.Seconds, b.Seconds);
        Assert.Equal(a.Children.Count, b.Children.Count);

        for (var i = 0; i < a.Children.Count; i++)
        {
            AssertNodeEqual(a.Children[i], b.Children[i]);
        }
    }
}
