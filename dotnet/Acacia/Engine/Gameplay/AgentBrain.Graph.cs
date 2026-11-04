#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Gameplay;

public abstract partial class AgentBrain
{
    private void ApplyPendingSwap()
    {
        if (_pendingSwap is not { } pending)
        {
            return;
        }

        _pendingSwap = null;

        if (_runner is null)
        {
            // Brain was reset/uninitialized between request and apply: adopt directly.
            _graph = pending.Ref;
            AdoptGraph(pending.Asset, pending.Table, raiseEvent: true);
            _initialized = true;
            return;
        }

        var previousAsset = _activeAsset;
        ulong previousRevision = _runner.ActiveGraphRevision;

        // The candidate asset and ordinal bindings were prepared at request time. Native execution
        // keeps old mappings through abort events, then activates these mappings with the new revision.
        try
        {
            _runner.SwapGraph(pending.Asset, pending.Table, pending.PreserveState);
        }
        catch
        {
            if (_runner.ActiveGraphRevision != previousRevision)
            {
                _graph = pending.Ref;
                _activeAsset = pending.Asset;
            }

            throw;
        }

        _graph = pending.Ref;
        _activeAsset = pending.Asset;
        OnGraphChanged?.Invoke(this, new GraphChangedEventArgs(previousAsset, pending.Asset));
    }

    private void AdoptGraph(BehaviorGraphAsset asset, LeafTable table, bool raiseEvent)
    {
        // Direct adoption always constructs a fresh runner starting from the graph's initial state;
        // there is no prior runtime to preserve. State preservation across graphs is handled by the
        // deferred SwapGraph path (which honors preserveState on the running instance).
        BehaviorGuards.RequireClock(_clock, _tickInterval, _pausePolicy);
        var previousAsset = _activeAsset;
        var previousRunner = _runner;
        _runner = new BehaviorRunner(this, asset, table, Scratch);
        _activeAsset = asset;
        _runner.ConfigureClock(_clock, _tickInterval, _pausePolicy);
        RebindRunnerEvents();
        previousRunner?.Dispose();

        if (raiseEvent)
        {
            OnGraphChanged?.Invoke(this, new GraphChangedEventArgs(previousAsset, asset));
        }
    }

    private void RebindRunnerEvents()
    {
        var runner = _runner;
        if (runner is null)
        {
            return;
        }

        // Events are bound once per runner instance. Native graph swaps retain this runner and its
        // handlers; only first adoption constructs and binds a new runner.
        runner.OnStateChanged += ForwardStateChanged;
        runner.OnTaskExit += ForwardTaskExit;
        runner.OnFeedback += ForwardFeedback;
    }

    private void ForwardStateChanged(object? sender, Behavior.StateChangedEventArgs e) =>
        OnStateChanged?.Invoke(this, e);

    private void ForwardTaskExit(object? sender, TaskExitEventArgs e) => OnTaskExit?.Invoke(this, e);

    private void ForwardFeedback(object? sender, FeedbackEventArgs e) => OnFeedback?.Invoke(this, e);

    private LeafTable BuildLeafTable()
    {
        var table = new LeafTable();
        if (this is ILeafProvider provider)
        {
            provider.BindLeaves(table);
        }

        return table;
    }

    private void ValidateContract(BehaviorGraphAsset asset, LeafTable table)
    {
        // The generated per-class LeafCatalog is a static member and therefore not reachable
        // polymorphically without reflection; binding the asset's required leaves against the
        // leaves actually bound into the table is the AOT-safe, equivalent check.
        BehaviorGraphBinding.BindLeaves(asset, table, GetType());

        if (asset.TargetBrain is { Length: > 0 } targetBrain &&
            !string.Equals(targetBrain, GetType().FullName, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"Behavior graph authored for '{targetBrain}' cannot be assigned to brain '{GetType().FullName}'.");
        }
    }

    private static BehaviorGraphAsset LoadAsset(AssetRef<BehaviorGraphAsset> graph)
    {
        if (graph.IsEmpty)
        {
            throw new InvalidOperationException("No behavior graph is assigned.");
        }

        using var handle = Assets.Load(graph);
        if (!handle.IsLoaded)
        {
            throw new InvalidOperationException(
                handle.Error ?? $"Behavior graph asset '{graph}' could not be loaded.");
        }

        return handle.Asset;
    }

    private readonly struct PendingSwap
    {
        public PendingSwap(
            AssetRef<BehaviorGraphAsset> @ref,
            BehaviorGraphAsset asset,
            LeafTable table,
            bool preserveState)
        {
            Ref = @ref;
            Asset = asset;
            Table = table;
            PreserveState = preserveState;
        }

        public AssetRef<BehaviorGraphAsset> Ref { get; }

        public BehaviorGraphAsset Asset { get; }

        public LeafTable Table { get; }

        public bool PreserveState { get; }
    }
}

/// <summary>Provides data for the <see cref="AgentBrain.OnGraphChanged"/> event.</summary>
public sealed class GraphChangedEventArgs : EventArgs
{
    /// <summary>Initializes a new instance of the <see cref="GraphChangedEventArgs"/> class.</summary>
    /// <param name="previousAsset">The graph asset that was previously active, or <see langword="null"/>.</param>
    /// <param name="newAsset">The graph asset now driving the brain.</param>
    public GraphChangedEventArgs(BehaviorGraphAsset? previousAsset, BehaviorGraphAsset newAsset)
    {
        ArgumentNullException.ThrowIfNull(newAsset);
        PreviousAsset = previousAsset;
        NewAsset = newAsset;
    }

    /// <summary>Gets the graph asset that was previously active, or <see langword="null"/>.</summary>
    public BehaviorGraphAsset? PreviousAsset { get; }

    /// <summary>Gets the graph asset now driving the brain.</summary>
    public BehaviorGraphAsset NewAsset { get; }
}
