#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Gameplay;

namespace Acacia.Engine.Tests;

internal static class BrainTestHarness
{
    private static ulong _nextEntity = 0x0000_0001_0000_1000UL;

    internal static ManagedBrainDriver<T> Drive<T>(BehaviorGraphAsset graph, out AssetRef<BehaviorGraphAsset> graphRef)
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
        out AssetRef<BehaviorGraphAsset> graphRef
    )
        where T : AgentBrain
    {
        graphRef = CacheAsset(graph);
        return Drive(brain, graphRef);
    }

    internal static ManagedBrainDriver<T> Drive<T>(T brain, AssetRef<BehaviorGraphAsset> graphRef)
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
        return new T { Entity = new EntityRef(entity) };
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

        BehaviorGraphBinding.BindLeaves(asset, table, brain.GetType());

        if (
            asset.TargetBrain is { Length: > 0 } targetBrain
            && !string.Equals(targetBrain, brain.GetType().FullName, StringComparison.Ordinal)
        )
        {
            throw new InvalidOperationException(
                $"Behavior graph authored for '{targetBrain}' cannot be assigned to brain '{brain.GetType().FullName}'."
            );
        }

        return table;
    }
}
