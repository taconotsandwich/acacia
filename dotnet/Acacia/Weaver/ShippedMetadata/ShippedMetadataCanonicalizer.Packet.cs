using System.Buffers.Binary;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Weaver;

internal static partial class ShippedMetadataCanonicalizer
{
    private static string BuildFieldTable(
        IReadOnlyList<CanonicalFixedField> fixedFields,
        IReadOnlyList<CanonicalDynamicField> dynamicFields,
        CanonicalStructLayout layout)
    {
        var records = new List<string>(fixedFields.Count + dynamicFields.Count);
        uint fieldId = 1;
        foreach (CanonicalFieldLayout field in layout.Fields
                     .OrderBy(field => field.Offset)
                     .ThenBy(field => field.Field.Name, StringComparer.Ordinal)
                     .ThenBy(field => field.Field.TypeTag))
        {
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
            records.Add($"{fieldId++}:{field.Name}:0:0:{tag}");
        }
        return string.Join(';', records);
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
        var accepted = new HashSet<string>(StringComparer.Ordinal);
        foreach (string name in fixedFields
                     .Select(field => field.Name)
                     .Concat(dynamicFields.Select(field => field.Name)))
        {
            if (!accepted.Add(name))
                throw new WeaverException($"type '{owner}' repeats field name '{name}'.");
        }
    }

    private static void ValidateMemberPath(string[]? memberPath, string name, string owner)
    {
        if (memberPath is null || memberPath.Length == 0 || memberPath.Any(string.IsNullOrEmpty))
            throw new WeaverException($"field '{owner}.{name}' has an invalid memberPath.");
        if (!string.Equals(string.Join('.', memberPath), name, StringComparison.Ordinal))
            throw new WeaverException($"field '{owner}.{name}' memberPath is not canonical.");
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
            throw new WeaverException($"{context} is outside the byte range: {value}.");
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
