#nullable enable

using System;

namespace Acacia.Engine.Behavior;

internal readonly struct BehaviorOwnerIdentity
{
    private BehaviorOwnerIdentity(Entity entity, ulong scriptTypeId, ulong attachmentIdentity)
    {
        Entity = entity;
        ScriptTypeId = scriptTypeId;
        AttachmentIdentity = attachmentIdentity;
    }

    internal Entity Entity { get; }

    internal ulong ScriptTypeId { get; }

    internal ulong AttachmentIdentity { get; }

    internal static BehaviorOwnerIdentity Capture(AcaciaScript owner)
    {
        ArgumentNullException.ThrowIfNull(owner);
        ScriptOwnerKey key = owner.PacketOwnerKey;
        return new BehaviorOwnerIdentity(
            new Entity { Bits = key.EntityBits },
            key.TypeId,
            key.TableOwnerId);
    }
}

internal sealed class BehaviorGraphBinding
{
    private BehaviorGraphBinding(
        BehaviorGraphDescriptor descriptor,
        LeafTable sourceLeaves,
        byte[] graphBytes,
        BehaviorLeafBinding[] leaves,
        ulong revision)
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
        ulong revision)
    {
        ArgumentNullException.ThrowIfNull(asset);
        ArgumentNullException.ThrowIfNull(leaves);
        if (revision == 0)
        {
            throw new ArgumentOutOfRangeException(nameof(revision));
        }

        BehaviorGraphDescriptor descriptor = asset.Descriptor
            ?? throw new InvalidOperationException("Behavior graph asset has no descriptor.");
        var bindings = new BehaviorLeafBinding[asset.RequiredLeaves.Count];
        for (var index = 0; index < bindings.Length; index++)
        {
            bindings[index] = BehaviorLeafBinding.Bind(asset.RequiredLeaves[index], leaves);
        }

        return new BehaviorGraphBinding(
            descriptor,
            leaves,
            asset.ToRuntimeBytes(),
            bindings,
            revision);
    }

    internal BehaviorLeafBinding GetLeaf(uint index, byte nativeKind)
    {
        if (index >= (uint)Leaves.Length)
        {
            throw new InvalidOperationException(
                $"Native behavior requested unknown leaf ordinal {index}.");
        }

        BehaviorLeafBinding binding = Leaves[index];
        if (nativeKind != (byte)binding.Requirement.Kind)
        {
            throw new InvalidOperationException(
                $"Native behavior leaf ordinal {index} reported kind {nativeKind}, " +
                $"but the active graph requires {binding.Requirement.Kind}.");
        }

        return binding;
    }

    internal RegionDescriptor GetRegion(uint index)
    {
        if (index >= (uint)Descriptor.Regions.Count)
        {
            throw new InvalidOperationException(
                $"Native behavior reported unknown region ordinal {index}.");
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
            throw new InvalidOperationException(
                $"Native behavior {field} state index {index} is invalid.");
        }

        if (!Descriptor.TryGetRegion(Descriptor.RootRegion, out RegionDescriptor root) ||
            root.Kind != RegionKind.Fsm ||
            index >= root.States.Count)
        {
            throw new InvalidOperationException(
                $"Native behavior {field} state index {index} does not exist in the root FSM.");
        }

        return root.States[index].Name;
    }

    internal static string GetState(RegionDescriptor region, int index, string field)
    {
        if (region.Kind != RegionKind.Fsm || index < 0 || index >= region.States.Count)
        {
            throw new InvalidOperationException(
                $"Native behavior {field} state index {index} does not exist in region '{region.Name}'.");
        }

        return region.States[index].Name;
    }
}

internal readonly struct BehaviorLeafBinding
{
    private BehaviorLeafBinding(
        LeafRequirement requirement,
        Func<bool>? condition,
        Func<LayerStatus>? task,
        Action? action)
    {
        Requirement = requirement;
        Condition = condition;
        Task = task;
        Action = action;
    }

    internal LeafRequirement Requirement { get; }

    internal Func<bool>? Condition { get; }

    internal Func<LayerStatus>? Task { get; }

    internal Action? Action { get; }

    internal static BehaviorLeafBinding Bind(LeafRequirement requirement, LeafTable leaves)
    {
        BehaviorGuards.RequireName(requirement.Name, nameof(requirement));
        BehaviorGuards.RequireLeafKind(requirement.Kind, nameof(requirement));
        return requirement.Kind switch
        {
            LeafKind.Condition when leaves.TryGetCondition(requirement.Name, out Func<bool> condition) =>
                new BehaviorLeafBinding(requirement, condition, null, null),
            LeafKind.Task when leaves.TryGetTask(requirement.Name, out Func<LayerStatus> task) =>
                new BehaviorLeafBinding(requirement, null, task, null),
            LeafKind.Action when leaves.TryGetAction(requirement.Name, out Action action) =>
                new BehaviorLeafBinding(requirement, null, null, action),
            _ => throw MissingLeaf(requirement),
        };
    }

    private static ArgumentException MissingLeaf(LeafRequirement requirement) =>
        new(
            $"Behavior graph references missing {requirement.Kind} leaf '{requirement.Name}'.",
            "leaves");
}
