#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;
using Xunit;

namespace Acacia.Engine.Tests;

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
