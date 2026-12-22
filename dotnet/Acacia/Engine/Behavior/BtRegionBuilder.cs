#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Builds a behavior-tree region: a single root node.</summary>
internal sealed class BtRegionBuilder : RegionBuilder
{
    private readonly string _name;
    private BtNode? _root;

    internal BtRegionBuilder(string name)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        _name = name;
    }

    /// <summary>Sets the BT root node.</summary>
    public BtRegionBuilder Root(BtNode node)
    {
        _root = node ?? throw new ArgumentNullException(nameof(node));
        return this;
    }

    internal override RegionDescriptor BuildRegion()
    {
        if (_root is null)
        {
            throw new InvalidOperationException($"Behavior-tree region '{_name}' has no root node.");
        }

        return new RegionDescriptor(_name, RegionKind.BehaviorTree, root: _root);
    }
}
