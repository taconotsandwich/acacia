#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;

namespace Acacia.Engine.Tests;

internal sealed class ManagedBrainDriver<T>
    where T : AgentBrain
{
    private readonly ManagedBehaviorOracle _oracle;
    private PendingSwap? _pendingSwap;

    internal ManagedBrainDriver(
        T brain,
        AssetRef<BehaviorGraphAsset> graph,
        BehaviorGraphAsset asset)
    {
        Brain = brain;
        ActiveGraph = graph;
        ActiveAsset = asset;

        var leaves = BrainTestHarness.BindAndValidate(brain, asset);
        _oracle = new ManagedBehaviorOracle(
            asset.Descriptor
                ?? throw new InvalidOperationException("Behavior graph asset has no descriptor."),
            leaves);
        _oracle.OnStateChanged += (_, e) => OnStateChanged?.Invoke(Brain, e);
        _oracle.OnTaskExit += (_, e) => OnTaskExit?.Invoke(Brain, e);
    }

    internal T Brain { get; }

    internal AssetRef<BehaviorGraphAsset> ActiveGraph { get; private set; }

    internal BehaviorGraphAsset ActiveAsset { get; private set; }

    internal string? CurrentState => _oracle.CurrentState;

    internal string? PreviousState => _oracle.PreviousState;

    internal LayerStatus Status => _oracle.Status;

    internal event EventHandler<StateChangedEventArgs>? OnStateChanged;

    internal event EventHandler<GraphChangedEventArgs>? OnGraphChanged;

    internal event EventHandler<TaskExitEventArgs>? OnTaskExit;

    internal void Tick(float dt = 0.016f)
    {
        ApplyPendingSwap();
        Time.DeltaTime = dt;
        _oracle.Tick(dt);
    }

    internal void ForceState(string state) => _oracle.ForceState(state);

    internal void ForceState(string region, string state) => _oracle.ForceState(region, state);

    internal void Reset() => _oracle.Reset();

    internal BehaviorSnapshot CaptureSnapshot() => _oracle.CaptureSnapshot();

    internal bool SetGraph(
        AssetRef<BehaviorGraphAsset> graph,
        bool preserveState = false)
    {
        var asset = BrainTestHarness.LoadAsset(graph);
        BrainTestHarness.BindAndValidate(Brain, asset);
        if (asset.Descriptor is null)
        {
            throw new InvalidOperationException(
                $"Managed brain driver rejected graph '{graph}': the asset has no descriptor.");
        }

        _pendingSwap = new PendingSwap(graph, asset, preserveState);
        return true;
    }

    private void ApplyPendingSwap()
    {
        if (_pendingSwap is not { } pending)
        {
            return;
        }

        _pendingSwap = null;
        var previousAsset = ActiveAsset;
        _oracle.SwapGraph(pending.Asset.Descriptor!, pending.PreserveState);
        ActiveGraph = pending.Graph;
        ActiveAsset = pending.Asset;
        OnGraphChanged?.Invoke(Brain, new GraphChangedEventArgs(previousAsset, pending.Asset));
    }

    private readonly struct PendingSwap
    {
        internal PendingSwap(
            AssetRef<BehaviorGraphAsset> graph,
            BehaviorGraphAsset asset,
            bool preserveState)
        {
            Graph = graph;
            Asset = asset;
            PreserveState = preserveState;
        }

        internal AssetRef<BehaviorGraphAsset> Graph { get; }

        internal BehaviorGraphAsset Asset { get; }

        internal bool PreserveState { get; }
    }
}
