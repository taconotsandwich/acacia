using System.Buffers.Binary;
using System.Text;
using System.Text.Json;

namespace Acacia.Weaver;

internal static partial class ShippedMetadataCanonicalizer
{
    private static (string Table, Dictionary<string, uint> FieldIds) BuildFieldTableAndIds(
        string ownerFullName,
        IReadOnlyList<CanonicalFixedField> fixedFields,
        IReadOnlyList<CanonicalDynamicField> dynamicFields,
        CanonicalStructLayout layout)
    {
        int total = checked(fixedFields.Count + dynamicFields.Count);
        var records = new List<string>(total);
        var fieldIds = new Dictionary<string, uint>(total, StringComparer.Ordinal);
        uint fieldId = 1;
        foreach (CanonicalFieldLayout field in layout.Fields
                     .OrderBy(field => field.Offset)
                     .ThenBy(field => field.Field.Name, StringComparer.Ordinal)
                     .ThenBy(field => field.Field.TypeTag))
        {
            if (!fieldIds.TryAdd(field.Field.Name, fieldId))
            {
                throw new WeaverException(
                    $"layout '{ownerFullName}' repeats canonical field '{field.Field.Name}'.");
            }
            records.Add(
                $"{fieldId++}:{field.Field.Name}:{field.Offset}:{field.Field.Size}:{field.Field.TypeTag}");
        }
        foreach (CanonicalDynamicField field in dynamicFields.OrderBy(
                     field => field.Name,
                     StringComparer.Ordinal))
        {
            byte tag = field.Kind switch
            {
                0 => field.ValueTag,
                1 => 240,
                2 => 241,
                3 => 242,
                4 => 243,
                _ => throw new WeaverException($"unsupported dynamic kind {field.Kind}."),
            };
            if (!fieldIds.TryAdd(field.Name, fieldId))
            {
                throw new WeaverException(
                    $"layout '{ownerFullName}' repeats canonical field '{field.Name}'.");
            }
            records.Add($"{fieldId++}:{field.Name}:0:0:{tag}");
        }
        return (string.Join(';', records), fieldIds);
    }

    private static void PushPacketDynamicLayout(List<byte> bytes, CanonicalDynamicField field)
    {
        PushString(bytes, field.Name);
        bytes.Add(field.Kind);
        bytes.Add(field.ElementTag);
        bytes.Add(field.KeyTag);
        bytes.Add(field.ValueTag);
        PushPacketAggregateLayout(bytes, field.ElementLayout);
        PushPacketAggregateLayout(bytes, field.KeyLayout);
        PushPacketAggregateLayout(bytes, field.ValueLayout);
        switch (field.Kind)
        {
            case 0:
                PushPacketRoleLayout(bytes, 2, field.ValueTag, field.ValueLayout);
                break;
            case 1:
            case 2:
            case 4:
                PushPacketRoleLayout(bytes, 1, field.ElementTag, field.ElementLayout);
                break;
            case 3:
                PushPacketRoleLayout(bytes, 2, field.ValueTag, field.ValueLayout);
                break;
            default:
                throw new WeaverException($"unsupported dynamic kind {field.Kind}.");
        }
    }

    private static void PushPacketAggregateLayout(
        List<byte> bytes,
        IReadOnlyList<CanonicalAggregateLeaf> layout)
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
        }
    }

    private static void PushPacketRoleLayout(
        List<byte> bytes,
        byte role,
        byte tag,
        IReadOnlyList<CanonicalAggregateLeaf> layout)
    {
        if (tag == ReferenceRidTag)
        {
            PushPacketRole(bytes, role, string.Empty);
            return;
        }
        if (tag != AggregateTag)
            return;
        foreach (CanonicalAggregateLeaf leaf in layout
                     .Where(leaf => leaf.Tag == ReferenceRidTag)
                     .OrderBy(leaf => leaf.Path, StringComparer.Ordinal))
        {
            PushPacketRole(bytes, role, leaf.Path);
        }
    }

    private static void PushPacketRole(List<byte> bytes, byte role, string path)
    {
        bytes.Add(role);
        PushString(bytes, path);
    }

    private static void PushReferenceDynamicLayout(List<byte> bytes, CanonicalDynamicField field)
    {
        PushString(bytes, field.Name);
        bytes.Add(field.Kind);
        bytes.Add(field.ElementTag);
        bytes.Add(field.KeyTag);
        bytes.Add(field.ValueTag);
        PushReferenceAggregateLayout(bytes, field.ElementLayout);
        PushReferenceAggregateLayout(bytes, field.KeyLayout);
        PushReferenceAggregateLayout(bytes, field.ValueLayout);
        switch (field.Kind)
        {
            case 0:
                PushReferenceRoleContracts(
                    bytes,
                    field.ValueTag,
                    field.ValueLayout,
                    field.ReferenceContract,
                    field.Name);
                break;
            case 1:
            case 2:
            case 4:
                PushReferenceRoleContracts(
                    bytes,
                    field.ElementTag,
                    field.ElementLayout,
                    field.ReferenceContract,
                    field.Name);
                break;
            case 3:
                PushReferenceRoleContracts(
                    bytes,
                    field.ValueTag,
                    field.ValueLayout,
                    field.ReferenceContract,
                    field.Name);
                break;
            default:
                throw new WeaverException($"unsupported dynamic kind {field.Kind}.");
        }
    }

    private static void PushReferenceAggregateLayout(
        List<byte> bytes,
        IReadOnlyList<CanonicalAggregateLeaf> layout)
    {
        PushUInt32(bytes, checked((uint)layout.Count));
        foreach (CanonicalAggregateLeaf leaf in layout)
        {
            PushString(bytes, leaf.Path);
            bytes.Add(leaf.Tag);
        }
    }

    private static void PushReferenceRoleContracts(
        List<byte> bytes,
        byte tag,
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        CanonicalReferenceContract? directContract,
        string fieldName)
    {
        if (tag == ReferenceRidTag)
        {
            PushString(bytes, RequireContract(directContract, fieldName));
            return;
        }
        if (tag != AggregateTag)
            return;
        foreach (CanonicalAggregateLeaf leaf in layout.Where(leaf => leaf.Tag == ReferenceRidTag))
        {
            PushString(bytes, RequireContract(leaf.ReferenceContract, $"{fieldName}:{leaf.Path}"));
        }
    }

    private static string RequireContract(CanonicalReferenceContract? contract, string context) =>
        contract?.DeclaredType
        ?? throw new WeaverException($"RID field '{context}' has no reference contract.");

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

    private static void PushUInt64(List<byte> bytes, ulong value)
    {
        Span<byte> encoded = stackalloc byte[sizeof(ulong)];
        BinaryPrimitives.WriteUInt64LittleEndian(encoded, value);
        bytes.AddRange(encoded.ToArray());
    }

    private static void ValidateAcceptedNames(
        string owner,
        IReadOnlyList<CanonicalFixedField> fixedFields,
        IReadOnlyList<CanonicalDynamicField> dynamicFields)
    {
        string[] paths = fixedFields
            .Select(field => field.Name)
            .Concat(dynamicFields.Select(field => field.Name))
            .OrderBy(name => name, StringComparer.Ordinal)
            .ToArray();
        for (int index = 0; index < paths.Length; index++)
        {
            string path = paths[index];
            if (string.Equals(path, ReservedScriptMetadataPath, StringComparison.Ordinal) ||
                path.StartsWith(ReservedScriptMetadataPath + ".", StringComparison.Ordinal))
            {
                throw new WeaverException(
                    $"ECS stored fields in {owner} contain path '{path}' in the reserved " +
                    $"script metadata namespace '{ReservedScriptMetadataPath}'.");
            }
            if (index > 0)
            {
                string previous = paths[index - 1];
                if (string.Equals(previous, path, StringComparison.Ordinal))
                    throw new WeaverException($"type '{owner}' repeats field name '{path}'.");
                if (IsDottedPathPrefix(previous, path))
                {
                    throw new WeaverException(
                        $"ECS stored fields in {owner} contains duplicate or prefix-conflicting " +
                        $"paths '{previous}' and '{path}'.");
                }
            }
        }
    }

    private static IReadOnlyList<string> ValidateMemberPath(
        string[]? memberPath,
        string name,
        string owner)
    {
        if (memberPath is null || memberPath.Length == 0)
        {
            throw new WeaverException($"ECS field '{owner}.{name}' has an empty memberPath.");
        }
        foreach (string segment in memberPath)
        {
            if (string.IsNullOrEmpty(segment) ||
                segment.Contains('.', StringComparison.Ordinal))
            {
                throw new WeaverException(
                    $"ECS field '{owner}.{name}' contains an empty or dot-qualified memberPath " +
                    "segment; every segment must name exactly one CLR field.");
            }
        }
        string joined = string.Join('.', memberPath);
        if (!string.Equals(joined, name, StringComparison.Ordinal))
        {
            throw new WeaverException(
                $"ECS field '{owner}.{name}' requires name to equal its exact memberPath '{joined}'.");
        }
        return memberPath;
    }

    private static void ValidateReferenceDefault(
        JsonElement value,
        bool isReference,
        string site,
        bool requireNull)
    {
        if (!isReference)
            return;
        bool isZero = value.ValueKind == JsonValueKind.Number &&
            value.TryGetUInt64(out ulong number) && number == 0;
        if (value.ValueKind != JsonValueKind.Null && (requireNull || !isZero))
            throw new WeaverException($"{site} reference declaration default must be null.");
    }

    private static void RegisterTypeId(Dictionary<ulong, string> registered, ulong id, string owner)
    {
        if (id == 0)
            throw new WeaverException($"{owner} uses reserved type ID zero.");
        if (registered.TryGetValue(id, out string? existing))
        {
            throw new WeaverException(
                $"type ID 0x{id:X16} is shared by '{existing}' and '{owner}'.");
        }
        registered.Add(id, owner);
    }

    private static string RequireText(string? value, string context, string assemblyIdentity)
    {
        if (string.IsNullOrEmpty(value))
            throw new WeaverException($"assembly '{assemblyIdentity}' has an empty {context}.");
        return value;
    }

    private static byte CheckedByte(int value, string context)
    {
        if (value is < byte.MinValue or > byte.MaxValue)
        {
            throw new WeaverException(
                $"{context} must be an integer from 0 through 255 (found {value}).");
        }
        return (byte)value;
    }

    private static bool IsPowerOfTwo(int value) => (value & (value - 1)) == 0;

    private sealed class Utf8OrdinalComparer : IComparer<string>
    {
        internal static Utf8OrdinalComparer Instance { get; } = new();

        public int Compare(string? left, string? right)
        {
            if (ReferenceEquals(left, right)) return 0;
            if (left is null) return -1;
            if (right is null) return 1;
            byte[] leftBytes = Encoding.UTF8.GetBytes(left);
            byte[] rightBytes = Encoding.UTF8.GetBytes(right);
            return leftBytes.AsSpan().SequenceCompareTo(rightBytes);
        }
    }
}
