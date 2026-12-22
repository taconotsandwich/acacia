#nullable enable

using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Behavior;

/// <summary>
/// An immutable behavior-graph descriptor: a set of named regions, one marked root. This is pure
/// data; bind logic via a <see cref="LeafTable"/> and execute with a <see cref="BehaviorRunner"/>.
/// </summary>
internal sealed class BehaviorGraphDescriptor
{
    private readonly Dictionary<string, RegionDescriptor> _regionsByName;

    /// <summary>Initializes a new instance of the <see cref="BehaviorGraphDescriptor"/> class.</summary>
    /// <param name="rootRegion">The name of the root region.</param>
    /// <param name="regions">The regions comprising the graph.</param>
    /// <param name="rootCompletion">What an execution does when the root reaches a terminal status.</param>
    /// <exception cref="ArgumentException">
    /// No region matches <paramref name="rootRegion"/>, or region names collide.
    /// </exception>
    public BehaviorGraphDescriptor(
        string rootRegion,
        IReadOnlyList<RegionDescriptor> regions,
        RootCompletion rootCompletion = RootCompletion.Repeat
    )
    {
        BehaviorGuards.RequireName(rootRegion, nameof(rootRegion));
        ArgumentNullException.ThrowIfNull(regions);
        BehaviorGuards.RequireRootCompletion(rootCompletion, nameof(rootCompletion));
        RootRegion = rootRegion;
        RootCompletion = rootCompletion;
        Regions = BehaviorGuards.CopyList(regions, nameof(regions));

        _regionsByName = new Dictionary<string, RegionDescriptor>(StringComparer.Ordinal);
        foreach (var region in Regions)
        {
            if (_regionsByName.ContainsKey(region.Name))
            {
                throw new ArgumentException($"Region '{region.Name}' is declared more than once.", nameof(regions));
            }

            _regionsByName[region.Name] = region;
        }

        if (!_regionsByName.ContainsKey(rootRegion))
        {
            throw new ArgumentException($"Root region '{rootRegion}' is not declared.", nameof(rootRegion));
        }

        BehaviorGraphShapeValidator.Validate(this);
    }

    /// <summary>Gets the name of the root region.</summary>
    public string RootRegion { get; }

    /// <summary>Gets what an execution does when the root reaches a terminal status.</summary>
    public RootCompletion RootCompletion { get; }

    /// <summary>Gets the regions comprising the graph.</summary>
    public IReadOnlyList<RegionDescriptor> Regions { get; }

    /// <summary>Attempts to resolve a region by name.</summary>
    internal bool TryGetRegion(string name, out RegionDescriptor region) =>
        _regionsByName.TryGetValue(name, out region!);
}
