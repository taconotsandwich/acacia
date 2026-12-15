
using Acacia.Shared;

namespace Acacia.Weaver.ShippedMetadata;

internal static partial class ShippedMetadataCanonicalizer
{
    private static ulong ComputeNetworkSchemaId(
        string fullName,
        IReadOnlyList<CanonicalDynamicField> dynamicFields,
        CanonicalStructLayout layout,
        IReadOnlyDictionary<string, CanonicalReferenceContract>? mergedContracts = null)
    {
        CanonicalFieldLayout[] fixedFields = layout.Fields
            .OrderBy(field => field.Offset)
            .ThenBy(field => field.Field.Name, StringComparer.Ordinal)
            .ThenBy(field => field.Field.TypeTag)
            .ToArray();
        CanonicalDynamicField[] orderedDynamic = dynamicFields
            .OrderBy(field => field.Name, StringComparer.Ordinal)
            .ToArray();
        int selectedCount = fixedFields.Count(field => field.Field.Replicated) +
            orderedDynamic.Count(field => field.Replicated);
        if (selectedCount == 0)
            return 0;

        var bytes = new List<byte>();
        PushString(bytes, "acacia-script-network-schema");
        PushUInt32(bytes, checked((uint)selectedCount));
        uint fieldId = 1;
        foreach (CanonicalFieldLayout field in fixedFields)
        {
            if (field.Field.Replicated)
            {
                PushUInt32(bytes, fieldId);
                bytes.Add(0);
                bytes.Add(ReplicationPolicyByte(field.Field.Replicated, field.Field.Predict, field.Field.Interpolate));
                bytes.Add(field.Field.TypeTag);
                if (field.Field.TypeTag == ScriptFieldTagContract.ReferenceRid)
                {
                    PushNetworkContract(
                        bytes,
                        field.Field.ReferenceContract,
                        field.Field.Name,
                        mergedContracts);
                }
            }
            fieldId = checked(fieldId + 1);
        }
        foreach (CanonicalDynamicField field in orderedDynamic)
        {
            if (field.Replicated)
            {
                PushUInt32(bytes, fieldId);
                bytes.Add(1);
                bytes.Add(ReplicationPolicyByte(field.Replicated, field.Predict, field.Interpolate));
                bytes.Add(field.Kind);
                bytes.Add(field.ElementTag);
                bytes.Add(field.KeyTag);
                bytes.Add(field.ValueTag);
                PushNetworkAggregateLayout(bytes, field.ElementLayout, mergedContracts);
                PushNetworkAggregateLayout(bytes, field.KeyLayout, mergedContracts);
                PushNetworkAggregateLayout(bytes, field.ValueLayout, mergedContracts);
                switch (field.Kind)
                {
                    case 0 when field.ValueTag == ScriptFieldTagContract.ReferenceRid:
                    case 3 when field.ValueTag == ScriptFieldTagContract.ReferenceRid:
                        PushNetworkContract(
                            bytes,
                            field.ReferenceContract,
                            field.Name,
                            mergedContracts);
                        break;
                    case 1 or 2 or 4 when field.ElementTag == ScriptFieldTagContract.ReferenceRid:
                        PushNetworkContract(
                            bytes,
                            field.ReferenceContract,
                            field.Name,
                            mergedContracts);
                        break;
                }
            }
            fieldId = checked(fieldId + 1);
        }

        ulong id = XxHash64.Hash(bytes.ToArray());
        if (id == 0)
            throw new WeaverException($"script type '{fullName}' produced reserved network schema ID zero.");
        return id;
    }

    private static void PushNetworkAggregateLayout(
        List<byte> bytes,
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        IReadOnlyDictionary<string, CanonicalReferenceContract>? mergedContracts)
    {
        CanonicalAggregateLeaf[] leaves = layout
            .OrderBy(leaf => leaf.Path, StringComparer.Ordinal)
            .ThenBy(leaf => leaf.Tag)
            .ToArray();
        PushUInt32(bytes, checked((uint)leaves.Length));
        foreach (CanonicalAggregateLeaf leaf in leaves)
        {
            PushString(bytes, leaf.Path);
            bytes.Add(leaf.Tag);
            if (leaf.Tag == ScriptFieldTagContract.ReferenceRid)
                PushNetworkContract(bytes, leaf.ReferenceContract, leaf.Path, mergedContracts);
        }
    }

    private static void PushNetworkContract(
        List<byte> bytes,
        CanonicalReferenceContract? contract,
        string context,
        IReadOnlyDictionary<string, CanonicalReferenceContract>? mergedContracts)
    {
        CanonicalReferenceContract required = contract
            ?? throw new WeaverException($"network RID field '{context}' has no reference contract.");
        if (mergedContracts is not null)
        {
            string declaredType = required.DeclaredType;
            if (!mergedContracts.TryGetValue(
                    declaredType,
                    out CanonicalReferenceContract? mergedContract) ||
                mergedContract is null)
            {
                throw new WeaverException(
                    $"network RID field '{context}' references missing merged contract " +
                    $"'{declaredType}'.");
            }
            required = mergedContract;
        }
        PushString(bytes, required.DeclaredType);
        CanonicalReferenceImplementer[] implementers = required.Implementers
            .OrderBy(implementer => implementer.FullName, StringComparer.Ordinal)
            .ToArray();
        PushUInt32(bytes, checked((uint)implementers.Length));
        foreach (CanonicalReferenceImplementer implementer in implementers)
        {
            PushString(bytes, implementer.FullName);
            PushUInt64(bytes, implementer.TypeId);
        }
    }

    internal static CanonicalTypeMetadata RecomputeNetworkSchemaId(
        CanonicalTypeMetadata type,
        IReadOnlyDictionary<string, CanonicalReferenceContract> mergedContracts)
    {
        ArgumentNullException.ThrowIfNull(type);
        ArgumentNullException.ThrowIfNull(mergedContracts);
        return type with
        {
            NetworkSchemaId = type.IsReferenceType
                ? 0
                : ComputeNetworkSchemaId(
                    type.FullName,
                    type.DynamicFields,
                    type.Layout,
                    mergedContracts),
        };
    }

    private static void ValidateReplicationPolicy(
        string owner,
        string field,
        bool replicated,
        bool predict,
        bool interpolate,
        byte? typeTag)
    {
        ValidateInterpolation(owner, field, interpolate, typeTag);
        if ((predict || interpolate) && !replicated)
        {
            throw new WeaverException(
                $"field '{owner}.{field}' enables prediction or interpolation without replication.");
        }
    }

    private static void ValidateInterpolation(string owner, string field, bool interpolate, byte? typeTag)
    {
        if (interpolate && typeTag is not (0 or 3 or >= 8 and <= 11))
            throw new WeaverException($"field '{owner}.{field}' interpolation requires fixed float, vector, or quaternion storage.");
    }

    private static byte ReplicationPolicyByte(bool replicated, bool predict, bool interpolate) =>
        checked((byte)((replicated ? 1 : 0) | (predict ? 2 : 0) | (interpolate ? 4 : 0)));

    private static (ulong Id, byte[] Signature) FinishFingerprint(
        List<byte> bytes,
        string fullName,
        string kind)
    {
        byte[] signature = bytes.ToArray();
        ulong id = XxHash64.Hash(signature);
        if (id == 0)
            throw new WeaverException($"{kind} type '{fullName}' produced reserved layout ID zero.");
        return (id, signature);
    }

}
