#nullable enable

using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Behavior;

internal sealed class BehaviorGraphBinding
{
    private BehaviorGraphBinding(
        BehaviorGraphDescriptor descriptor,
        LeafTable sourceLeaves,
        byte[] graphBytes,
        BehaviorLeafBinding[] leaves,
        ulong revision
    )
    {
        Descriptor = descriptor;
        SourceLeaves = sourceLeaves;
        GraphBytes = graphBytes;
        Leaves = leaves;
        Revision = revision;
    }

    internal BehaviorGraphDescriptor Descriptor { get; }

    internal LeafTable SourceLeaves { get; }

    internal byte[] GraphBytes { get; }

    internal BehaviorLeafBinding[] Leaves { get; }

    internal ulong Revision { get; }

    internal static BehaviorGraphBinding Create(
        BehaviorGraphAsset asset,
        LeafTable leaves,
        ulong revision,
        Type ownerType
    )
    {
        ArgumentNullException.ThrowIfNull(asset);
        ArgumentNullException.ThrowIfNull(leaves);
        if (revision == 0)
        {
            throw new ArgumentOutOfRangeException(nameof(revision));
        }

        BehaviorGraphDescriptor descriptor = asset.Descriptor
            ?? throw new InvalidOperationException("Behavior graph asset has no descriptor.");
        return new BehaviorGraphBinding(
            descriptor,
            leaves,
            asset.ToRuntimeBytes(),
            BindLeaves(asset, leaves, ownerType),
            revision
        );
    }

    /// <summary>
    /// Resolves every leaf the graph requires. All failures are reported together, before the graph
    /// runs: a graph that binds has nothing left to discover at execution time.
    /// </summary>
    internal static BehaviorLeafBinding[] BindLeaves(BehaviorGraphAsset asset, LeafTable leaves, Type ownerType)
    {
        var problems = new List<BehaviorBindingProblem>();
        var bindings = new BehaviorLeafBinding[asset.RequiredLeaves.Count];
        for (var index = 0; index < bindings.Length; index++)
        {
            bindings[index] = BehaviorLeafBinding.Bind(asset.RequiredLeaves[index], leaves, problems);
        }

        if (problems.Count > 0)
        {
            throw new BehaviorContractException(ownerType, asset, problems);
        }

        return bindings;
    }

    internal BehaviorLeafBinding GetLeaf(uint index, byte nativeKind)
    {
        if (index >= (uint)Leaves.Length)
        {
            throw new InvalidOperationException($"Native behavior requested unknown leaf ordinal {index}.");
        }

        BehaviorLeafBinding binding = Leaves[index];
        if (nativeKind != (byte)binding.Requirement.Kind)
        {
            throw new InvalidOperationException(
                $"Native behavior leaf ordinal {index} reported kind {nativeKind}, "
                    + $"but the active graph requires {binding.Requirement.Kind}."
            );
        }

        return binding;
    }

    internal RegionDescriptor GetRegion(uint index)
    {
        if (index >= (uint)Descriptor.Regions.Count)
        {
            throw new InvalidOperationException($"Native behavior reported unknown region ordinal {index}.");
        }

        return Descriptor.Regions[(int)index];
    }

    internal string? GetRootState(int index, string field)
    {
        if (index == -1)
        {
            return null;
        }

        if (index < -1)
        {
            throw new InvalidOperationException($"Native behavior {field} state index {index} is invalid.");
        }

        if (
            !Descriptor.TryGetRegion(Descriptor.RootRegion, out RegionDescriptor root)
            || root.Kind != RegionKind.Fsm
            || index >= root.States.Count
        )
        {
            throw new InvalidOperationException(
                $"Native behavior {field} state index {index} does not exist in the root FSM."
            );
        }

        return root.States[index].Name;
    }

    internal static string GetState(RegionDescriptor region, int index, string field)
    {
        if (region.Kind != RegionKind.Fsm || index < 0 || index >= region.States.Count)
        {
            throw new InvalidOperationException(
                $"Native behavior {field} state index {index} does not exist in region '{region.Name}'."
            );
        }

        return region.States[index].Name;
    }
}
