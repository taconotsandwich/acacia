using System.Buffers.Binary;
using System.Text;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private sealed record OwnerLayoutMetadata(
        ulong LayoutId,
        byte[] Signature,
        IReadOnlyDictionary<string, uint> FieldIds);

    private static OwnerLayoutMetadata ComputeScriptPacketLayoutMetadata(ManifestType type)
    {
        (int[] offsets, int blobSize, int blobAlignment) = ComputeLayoutShape(type.FixedFields);
        Dictionary<string, uint> fieldIds = ComputeCanonicalFieldIds(type);
        var bytes = new List<byte>();
        PushString(bytes, "acacia-script-packet-layout-v1");
        bytes.Add(0);
        PushUInt32(bytes, checked((uint)blobSize));
        PushUInt32(bytes, checked((uint)blobAlignment));

        var fixedFields = type.FixedFields
            .Select((field, index) => (Field: field, Offset: offsets[index]))
            .OrderBy(item => item.Offset)
            .ThenBy(item => item.Field.Name, StringComparer.Ordinal)
            .ThenBy(item => item.Field.Tag)
            .ToArray();
        PushUInt32(bytes, checked((uint)fixedFields.Length));
        foreach ((ManifestField field, int offset) in fixedFields)
        {
            PushString(bytes, field.Name);
            bytes.Add(field.Tag);
            PushUInt16(bytes, checked((ushort)offset));
            PushUInt32(bytes, checked((uint)field.Size));
            if (field.Tag == SerializedReferenceRidTypeTag)
                PushPacketRole(bytes, 0, string.Empty);
        }

        ManifestDynamicField[] dynamicFields = type.DynamicFields
            .OrderBy(field => field.Name, StringComparer.Ordinal)
            .ToArray();
        PushUInt32(bytes, checked((uint)dynamicFields.Length));
        foreach (ManifestDynamicField field in dynamicFields)
            PushPacketDynamicLayout(bytes, field);

        byte[] signature = bytes.ToArray();
        ulong layoutId = Acacia.Weaver.XxHash64.Hash(signature);
        if (layoutId == 0)
            throw new WeaverException($"script type '{type.FullName}' produced reserved layout ID zero.");
        return new OwnerLayoutMetadata(layoutId, signature, fieldIds);
    }

    private static OwnerLayoutMetadata ComputeReferenceLayoutMetadata(ManifestType type)
    {
        (int[] offsets, int blobSize, int blobAlignment) = ComputeLayoutShape(type.FixedFields);
        Dictionary<string, uint> fieldIds = ComputeCanonicalFieldIds(type);
        var bytes = new List<byte>();
        PushString(bytes, "acacia-reference-layout-v1");
        PushUInt32(bytes, checked((uint)blobSize));
        PushUInt32(bytes, checked((uint)blobAlignment));

        var fixedFields = type.FixedFields
            .Select((field, index) => (Field: field, Offset: offsets[index]))
            .OrderBy(item => item.Offset)
            .ThenBy(item => item.Field.Name, Utf8OrdinalComparer.Instance)
            .ThenBy(item => item.Field.Tag)
            .ToArray();
        PushUInt32(bytes, checked((uint)fixedFields.Length));
        foreach ((ManifestField field, int offset) in fixedFields)
        {
            PushString(bytes, field.Name);
            bytes.Add(field.Tag);
            PushUInt16(bytes, checked((ushort)offset));
            if (field.Tag == SerializedReferenceRidTypeTag)
                PushString(bytes, RequireContract(field.ReferenceContract, field.Name));
        }

        ManifestDynamicField[] dynamicFields = type.DynamicFields
            .OrderBy(field => field.Name, Utf8OrdinalComparer.Instance)
            .ToArray();
        PushUInt32(bytes, checked((uint)dynamicFields.Length));
        foreach (ManifestDynamicField field in dynamicFields)
            PushReferenceDynamicLayout(bytes, field);

        byte[] signature = bytes.ToArray();
        ulong layoutId = Acacia.Weaver.XxHash64.Hash(signature);
        if (layoutId == 0)
            throw new WeaverException($"reference type '{type.FullName}' produced reserved layout ID zero.");
        return new OwnerLayoutMetadata(layoutId, signature, fieldIds);
    }

    private static (int[] Offsets, int Size, int Alignment) ComputeLayoutShape(
        IReadOnlyList<ManifestField> fields)
    {
        int[] offsets = ComputeLayout(fields);
        int alignment = 1;
        int end = 0;
        for (int index = 0; index < fields.Count; index++)
        {
            alignment = Math.Max(alignment, fields[index].Align);
            end = checked(offsets[index] + fields[index].Size);
        }
        int padding = (alignment - end % alignment) % alignment;
        return (offsets, checked(end + padding), alignment);
    }

    private static void PushPacketDynamicLayout(List<byte> bytes, ManifestDynamicField field)
    {
        PushString(bytes, field.Name);
        bytes.Add(checked((byte)field.Kind));
        bytes.Add(field.ElementTag);
        bytes.Add(field.KeyTag);
        bytes.Add(field.ValueTag);
        PushPacketAggregateLayout(bytes, field.ElementLayout);
        PushPacketAggregateLayout(bytes, field.KeyLayout);
        PushPacketAggregateLayout(bytes, field.ValueLayout);
        switch (field.Kind)
        {
            case DynamicScalarKind:
                PushPacketRoleLayout(bytes, 2, field.ValueTag, field.ValueLayout);
                break;
            case DynamicArrayKind:
            case DynamicListKind:
            case DynamicSetKind:
                PushPacketRoleLayout(bytes, 1, field.ElementTag, field.ElementLayout);
                break;
            case DynamicDictionaryKind:
                if (field.KeyTag == SerializedReferenceRidTypeTag ||
                    field.KeyTag == AggregateCollectionTypeTag &&
                    field.KeyLayout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag))
                {
                    throw new WeaverException(
                        $"script packet field '{field.Name}' contains a RID dictionary key.");
                }
                PushPacketRoleLayout(bytes, 2, field.ValueTag, field.ValueLayout);
                break;
            default:
                throw new WeaverException(
                    $"script packet field '{field.Name}' has unsupported kind {field.Kind}.");
        }
    }

    private static void PushPacketAggregateLayout(
        List<byte> bytes,
        IReadOnlyList<ManifestLayoutLeaf> layout)
    {
        ManifestLayoutLeaf[] leaves = layout
            .OrderBy(leaf => string.Join('.', leaf.Path), StringComparer.Ordinal)
            .ThenBy(leaf => leaf.Tag)
            .ToArray();
        PushUInt32(bytes, checked((uint)leaves.Length));
        foreach (ManifestLayoutLeaf leaf in leaves)
        {
            PushString(bytes, string.Join('.', leaf.Path));
            bytes.Add(leaf.Tag);
        }
    }

    private static void PushPacketRoleLayout(
        List<byte> bytes,
        byte role,
        byte tag,
        IReadOnlyList<ManifestLayoutLeaf> layout)
    {
        if (tag == SerializedReferenceRidTypeTag)
        {
            PushPacketRole(bytes, role, string.Empty);
            return;
        }
        if (tag != AggregateCollectionTypeTag)
            return;
        foreach (ManifestLayoutLeaf leaf in layout
                     .Where(leaf => leaf.Tag == SerializedReferenceRidTypeTag)
                     .OrderBy(leaf => string.Join('.', leaf.Path), StringComparer.Ordinal))
        {
            PushPacketRole(bytes, role, string.Join('.', leaf.Path));
        }
    }

    private static void PushPacketRole(List<byte> bytes, byte role, string path)
    {
        bytes.Add(role);
        PushString(bytes, path);
    }

    private static void PushReferenceDynamicLayout(
        List<byte> bytes,
        ManifestDynamicField field)
    {
        PushString(bytes, field.Name);
        bytes.Add(checked((byte)field.Kind));
        bytes.Add(field.ElementTag);
        bytes.Add(field.KeyTag);
        bytes.Add(field.ValueTag);
        PushReferenceAggregateLayout(bytes, field.ElementLayout);
        PushReferenceAggregateLayout(bytes, field.KeyLayout);
        PushReferenceAggregateLayout(bytes, field.ValueLayout);
        switch (field.Kind)
        {
            case DynamicScalarKind:
                PushReferenceRoleContracts(
                    bytes,
                    field.ValueTag,
                    field.ValueLayout,
                    field.ReferenceContract,
                    field.Name);
                break;
            case DynamicArrayKind:
            case DynamicListKind:
            case DynamicSetKind:
                PushReferenceRoleContracts(
                    bytes,
                    field.ElementTag,
                    field.ElementLayout,
                    field.ReferenceContract,
                    field.Name);
                break;
            case DynamicDictionaryKind:
                if (field.KeyTag == SerializedReferenceRidTypeTag ||
                    field.KeyTag == AggregateCollectionTypeTag &&
                    field.KeyLayout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag))
                {
                    throw new WeaverException(
                        $"reference field '{field.Name}' contains a RID dictionary key.");
                }
                PushReferenceRoleContracts(
                    bytes,
                    field.ValueTag,
                    field.ValueLayout,
                    field.ReferenceContract,
                    field.Name);
                break;
            default:
                throw new WeaverException(
                    $"reference field '{field.Name}' has unsupported kind {field.Kind}.");
        }
    }

    private static void PushReferenceAggregateLayout(
        List<byte> bytes,
        IReadOnlyList<ManifestLayoutLeaf> layout)
    {
        PushUInt32(bytes, checked((uint)layout.Count));
        foreach (ManifestLayoutLeaf leaf in layout)
        {
            PushString(bytes, string.Join('.', leaf.Path));
            bytes.Add(leaf.Tag);
        }
    }

    private static void PushReferenceRoleContracts(
        List<byte> bytes,
        byte tag,
        IReadOnlyList<ManifestLayoutLeaf> layout,
        ManifestReferenceContract? directContract,
        string fieldName)
    {
        if (tag == SerializedReferenceRidTypeTag)
        {
            PushString(bytes, RequireContract(directContract, fieldName));
            return;
        }
        if (tag != AggregateCollectionTypeTag)
            return;
        foreach (ManifestLayoutLeaf leaf in layout.Where(
                     leaf => leaf.Tag == SerializedReferenceRidTypeTag))
        {
            PushString(
                bytes,
                RequireContract(
                    leaf.ReferenceContract,
                    $"{fieldName}:{string.Join('.', leaf.Path)}"));
        }
    }

    private static string RequireContract(
        ManifestReferenceContract? contract,
        string fieldName)
        => contract?.DeclaredType
            ?? throw new WeaverException($"RID field '{fieldName}' has no reference contract.");

    private static void PushString(List<byte> bytes, string value)
    {
        byte[] encoded = Encoding.UTF8.GetBytes(value);
        PushUInt32(bytes, checked((uint)encoded.Length));
        bytes.AddRange(encoded);
    }

    private static void PushUInt16(List<byte> bytes, ushort value)
    {
        Span<byte> encoded = stackalloc byte[sizeof(ushort)];
        BinaryPrimitives.WriteUInt16LittleEndian(encoded, value);
        bytes.AddRange(encoded.ToArray());
    }

    private static void PushUInt32(List<byte> bytes, uint value)
    {
        Span<byte> encoded = stackalloc byte[sizeof(uint)];
        BinaryPrimitives.WriteUInt32LittleEndian(encoded, value);
        bytes.AddRange(encoded.ToArray());
    }

    private static Dictionary<string, OwnerLayoutMetadata> BuildOwnerLayoutMetadata(
        ModuleDefinition module,
        IReadOnlyList<ManifestType> scriptTypes,
        IReadOnlyList<ManifestType> referenceTypes)
    {
        var result = new Dictionary<string, OwnerLayoutMetadata>(StringComparer.Ordinal);
        var scriptDefinitions = new HashSet<TypeDefinition>();
        var scriptSignatures = new Dictionary<ulong, byte[]>();
        foreach (ManifestType type in scriptTypes)
        {
            TypeDefinition definition = ResolveLocalManifestTypeDefinition(module, type.FullName);
            OwnerLayoutMetadata metadata = ComputeScriptPacketLayoutMetadata(type);
            RecordLayoutSignature(scriptSignatures, metadata, type.FullName, "script packet");
            if (!scriptDefinitions.Add(definition) && TotalGenericArity(definition) == 0)
            {
                throw new WeaverException(
                    $"managed type '{definition.FullName}' has more than one script packet layout identity.");
            }
            result.Add(type.FullName, metadata);
        }

        var referenceDefinitions = new HashSet<TypeDefinition>();
        var referenceSignatures = new Dictionary<ulong, byte[]>();
        foreach (ManifestType type in referenceTypes)
        {
            TypeDefinition definition = ResolveLocalManifestTypeDefinition(module, type.FullName);
            OwnerLayoutMetadata metadata = ComputeReferenceLayoutMetadata(type);
            RecordLayoutSignature(referenceSignatures, metadata, type.FullName, "reference");
            if (scriptDefinitions.Contains(definition))
            {
                throw new WeaverException(
                    $"managed type '{definition.FullName}' has colliding script/reference layout identities.");
            }
            if (!referenceDefinitions.Add(definition) && TotalGenericArity(definition) == 0)
            {
                throw new WeaverException(
                    $"managed type '{definition.FullName}' has more than one reference layout identity.");
            }
            result.Add(type.FullName, metadata);
        }
        return result;
    }

    private static void RecordLayoutSignature(
        Dictionary<ulong, byte[]> signatures,
        OwnerLayoutMetadata metadata,
        string fullName,
        string kind)
    {
        if (signatures.TryGetValue(metadata.LayoutId, out byte[]? existing))
        {
            if (!existing.AsSpan().SequenceEqual(metadata.Signature))
            {
                throw new WeaverException(
                    $"distinct {kind} layouts collide at 0x{metadata.LayoutId:X16} ({fullName}).");
            }
            return;
        }
        signatures.Add(metadata.LayoutId, metadata.Signature);
    }
}
