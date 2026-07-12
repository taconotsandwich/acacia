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

    private static Dictionary<TypeDefinition, OwnerLayoutMetadata> BuildOwnerLayoutMetadata(
        ModuleDefinition module,
        IReadOnlyList<ManifestType> scriptTypes,
        IReadOnlyList<ManifestType> referenceTypes)
    {
        var result = new Dictionary<TypeDefinition, OwnerLayoutMetadata>();
        var scriptDefinitions = new HashSet<TypeDefinition>();
        var scriptSignatures = new Dictionary<ulong, byte[]>();
        foreach (ManifestType type in scriptTypes)
        {
            TypeDefinition definition = ResolveLocalManifestTypeDefinition(module, type.FullName);
            OwnerLayoutMetadata metadata = ComputeScriptPacketLayoutMetadata(type);
            RecordLayoutSignature(scriptSignatures, metadata, type.FullName, "script packet");
            scriptDefinitions.Add(definition);
            if (!result.TryAdd(definition, metadata))
            {
                throw new WeaverException(
                    $"managed type '{definition.FullName}' has more than one script packet layout identity.");
            }
        }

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
            if (result.TryAdd(definition, metadata))
                continue;
            if (TotalGenericArity(definition) == 0)
            {
                throw new WeaverException(
                    $"managed type '{definition.FullName}' has more than one reference layout identity.");
            }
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

    private static void EmbedOwnerLayoutMetadata(
        ModuleDefinition module,
        IReadOnlyList<ManifestType> scriptTypes,
        IReadOnlyList<ManifestType> referenceTypes,
        IReadOnlyDictionary<TypeDefinition, OwnerLayoutMetadata> metadata)
    {
        TypeDefinition scriptBase = WeaveApi.ResolveEngineType(module, AcaciaScriptFullName, out _);
        MethodDefinition scriptLayoutGetter = scriptBase.Methods.FirstOrDefault(method =>
            method.Name == "get_WovenScriptLayoutId" && method.Parameters.Count == 0)
            ?? throw new WeaverException(
                $"'{AcaciaScriptFullName}' has no WovenScriptLayoutId getter.");
        foreach (ManifestType type in scriptTypes)
        {
            TypeDefinition definition = ResolveLocalManifestTypeDefinition(module, type.FullName);
            AddConstantOverride(
                module,
                definition,
                scriptLayoutGetter,
                metadata[definition].LayoutId);
        }

        foreach (IGrouping<TypeDefinition, ManifestType> group in referenceTypes
                     .GroupBy(type => ResolveLocalManifestTypeDefinition(module, type.FullName)))
        {
            TypeDefinition definition = group.Key;
            (ManifestType Manifest, TypeReference ClosedType, OwnerLayoutMetadata Metadata)[] variants =
                group
                    .OrderBy(type => type.FullName, StringComparer.Ordinal)
                    .Select(type =>
                    {
                        ResolvedManifestType resolved = ResolveManifestType(module, type.FullName);
                        return (type, resolved.ClosedType, ComputeReferenceLayoutMetadata(type));
                    })
                    .ToArray();
            bool needsDispatch = variants.Length != 1 || TotalGenericArity(definition) != 0;
            if (!needsDispatch)
            {
                AddConstantProperty(
                    module,
                    definition,
                    "AcaciaReferenceTypeId",
                    variants[0].Manifest.TypeId);
                AddConstantProperty(
                    module,
                    definition,
                    "AcaciaReferenceLayoutId",
                    variants[0].Metadata.LayoutId);
                continue;
            }
            AddDispatchedConstantProperty(
                module,
                definition,
                "AcaciaReferenceTypeId",
                variants.Select(variant => (variant.ClosedType, variant.Manifest.TypeId)).ToArray());
            AddDispatchedConstantProperty(
                module,
                definition,
                "AcaciaReferenceLayoutId",
                variants.Select(variant => (variant.ClosedType, variant.Metadata.LayoutId)).ToArray());
        }
    }

    private static void AddConstantOverride(
        ModuleDefinition module,
        TypeDefinition type,
        MethodDefinition baseGetter,
        ulong value)
    {
        if (type.Methods.Any(method => method.Name == baseGetter.Name && method.Parameters.Count == 0))
            throw new WeaverException($"type '{type.FullName}' collides with Weaver-owned layout metadata.");
        var getter = new MethodDefinition(
            baseGetter.Name,
            MethodAttributes.Family | MethodAttributes.Virtual | MethodAttributes.HideBySig |
                MethodAttributes.SpecialName,
            module.TypeSystem.UInt64);
        getter.Overrides.Add(module.ImportReference(baseGetter));
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldc_I8, unchecked((long)value));
        il.Emit(OpCodes.Ret);
        type.Methods.Add(getter);
    }

    private static void AddConstantProperty(
        ModuleDefinition module,
        TypeDefinition type,
        string name,
        ulong value)
    {
        if (type.Properties.Any(property => property.Name == name) ||
            type.Methods.Any(method => method.Name == $"get_{name}"))
        {
            throw new WeaverException($"type '{type.FullName}' collides with Weaver-owned {name} metadata.");
        }
        var getter = new MethodDefinition(
            $"get_{name}",
            MethodAttributes.Public | MethodAttributes.Final | MethodAttributes.Virtual |
                MethodAttributes.HideBySig | MethodAttributes.NewSlot | MethodAttributes.SpecialName,
            module.TypeSystem.UInt64);
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldc_I8, unchecked((long)value));
        il.Emit(OpCodes.Ret);
        type.Methods.Add(getter);
        type.Properties.Add(new PropertyDefinition(name, PropertyAttributes.None, module.TypeSystem.UInt64)
        {
            GetMethod = getter,
        });
    }

    private static void AddDispatchedConstantProperty(
        ModuleDefinition module,
        TypeDefinition type,
        string name,
        IReadOnlyList<(TypeReference ClosedType, ulong Value)> variants)
    {
        if (variants.Count == 0)
            throw new ArgumentException("A dispatched metadata property requires at least one variant.", nameof(variants));
        if (type.Properties.Any(property => property.Name == name) ||
            type.Methods.Any(method => method.Name == $"get_{name}"))
        {
            throw new WeaverException($"type '{type.FullName}' collides with Weaver-owned {name} metadata.");
        }
        var getter = new MethodDefinition(
            $"get_{name}",
            MethodAttributes.Public | MethodAttributes.Final | MethodAttributes.Virtual |
                MethodAttributes.HideBySig | MethodAttributes.NewSlot | MethodAttributes.SpecialName,
            module.TypeSystem.UInt64);
        ILProcessor il = getter.Body.GetILProcessor();
        foreach ((TypeReference closedType, ulong value) in variants)
        {
            Instruction mismatch = il.Create(OpCodes.Nop);
            EmitExactRuntimeTypeTest(module, il, closedType, mismatch);
            il.Emit(OpCodes.Ldc_I8, unchecked((long)value));
            il.Emit(OpCodes.Ret);
            il.Append(mismatch);
        }
        EmitUnsupportedReferenceLayout(module, il, type);
        type.Methods.Add(getter);
        type.Properties.Add(new PropertyDefinition(name, PropertyAttributes.None, module.TypeSystem.UInt64)
        {
            GetMethod = getter,
        });
    }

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
