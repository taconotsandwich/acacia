
#nullable enable


namespace Acacia.Engine.Behavior;

/// <summary>
/// Ergonomic in-memory builder for a <see cref="BehaviorGraphDescriptor"/>. Construct regions with
/// <see cref="Fsm"/> / <see cref="Bt"/>, populate them through the returned region builders, then
/// call <see cref="Build"/>. The produced descriptor is pure data.
/// </summary>
public sealed class GraphBuilder
{
    private readonly List<RegionBuilder> _regions = new();
    private readonly HashSet<string> _regionNames = new(StringComparer.Ordinal);
    private string? _rootRegion;

    /// <summary>Gets or sets what an execution does when the root reaches a terminal status.</summary>
    public RootCompletion RootCompletion { get; set; } = RootCompletion.Repeat;

    /// <summary>Begins an FSM region.</summary>
    /// <param name="name">The unique region name.</param>
    /// <param name="initial">The initial state name.</param>
    /// <param name="root">Whether this region is the graph root.</param>
    /// <returns>A builder for configuring states and transitions.</returns>
    public FsmRegionBuilder Fsm(string name, string initial, bool root = false)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        BehaviorGuards.RequireName(initial, nameof(initial));
        AddRegionName(name);
        var builder = new FsmRegionBuilder(name, initial);
        _regions.Add(builder);
        if (root)
        {
            SetRoot(name);
        }

        return builder;
    }

    /// <summary>Begins a behavior-tree region.</summary>
    /// <param name="name">The unique region name.</param>
    /// <param name="root">Whether this region is the graph root.</param>
    /// <returns>A builder for setting the BT root node.</returns>
    public BtRegionBuilder Bt(string name, bool root = false)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        AddRegionName(name);
        var builder = new BtRegionBuilder(name);
        _regions.Add(builder);
        if (root)
        {
            SetRoot(name);
        }

        return builder;
    }

    /// <summary>Builds the immutable graph descriptor.</summary>
    /// <exception cref="InvalidOperationException">No region was marked as root.</exception>
    public BehaviorGraphDescriptor Build()
    {
        if (_rootRegion is null)
        {
            throw new InvalidOperationException("No root region was specified; mark one region with root: true.");
        }

        var regions = new List<RegionDescriptor>(_regions.Count);
        foreach (var region in _regions)
        {
            regions.Add(region.BuildRegion());
        }

        return new BehaviorGraphDescriptor(_rootRegion, regions, RootCompletion);
    }

    private void SetRoot(string name)
    {
        if (_rootRegion is not null)
        {
            throw new InvalidOperationException($"Root region already set to '{_rootRegion}'.");
        }

        _rootRegion = name;
    }

    private void AddRegionName(string name)
    {
        if (!_regionNames.Add(name))
            throw new ArgumentException($"Region '{name}' is already declared.", nameof(name));
    }
}
