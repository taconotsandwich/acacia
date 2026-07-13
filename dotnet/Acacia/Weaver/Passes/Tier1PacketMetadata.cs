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

    private static void EmbedOwnerLayoutMetadata(
        ModuleDefinition module,
        IReadOnlyList<ManifestType> scriptTypes,
        IReadOnlyList<ManifestType> referenceTypes,
        IReadOnlyDictionary<string, OwnerLayoutMetadata> metadata)
    {
        TypeDefinition scriptBase = WeaveApi.ResolveEngineType(module, AcaciaScriptFullName, out _);
        MethodDefinition scriptLayoutGetter = scriptBase.Methods.FirstOrDefault(method =>
            method.Name == "get_WovenScriptLayoutId" && method.Parameters.Count == 0)
            ?? throw new WeaverException(
                $"'{AcaciaScriptFullName}' has no WovenScriptLayoutId getter.");
        foreach (IGrouping<TypeDefinition, ManifestType> group in scriptTypes
                     .GroupBy(type => ResolveLocalManifestTypeDefinition(module, type.FullName)))
        {
            TypeDefinition definition = group.Key;
            (TypeReference ClosedType, ulong LayoutId)[] variants = group
                .OrderBy(type => type.FullName, StringComparer.Ordinal)
                .Select(type => (
                    ResolveManifestType(module, type.FullName).ClosedType,
                    metadata[type.FullName].LayoutId))
                .ToArray();
            ValidateClosedVariantIdentities(
                definition,
                variants.Select(variant => variant.ClosedType));
            if (variants.Length == 1 && TotalGenericArity(definition) == 0)
            {
                AddConstantOverride(module, definition, scriptLayoutGetter, variants[0].LayoutId);
            }
            else
            {
                AddDispatchedConstantOverride(module, definition, scriptLayoutGetter, variants);
            }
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
                        return (type, resolved.ClosedType, metadata[type.FullName]);
                    })
                    .ToArray();
            ValidateClosedVariantIdentities(
                definition,
                variants.Select(variant => variant.ClosedType));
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

    private static void ValidateClosedVariantIdentities(
        TypeDefinition definition,
        IEnumerable<TypeReference> variants)
    {
        TypeReference[] values = variants.ToArray();
        if (values.Select(type => type.FullName).Distinct(StringComparer.Ordinal).Count() !=
            values.Length)
        {
            throw new WeaverException(
                $"managed generic type '{definition.FullName}' repeats a closed manifest identity.");
        }
    }

    private static void PatchGeneratedLayoutPlaceholders(
        ModuleDefinition module,
        IReadOnlyList<ManifestType> scriptTypes,
        IReadOnlyList<ManifestType> referenceTypes,
        IReadOnlyDictionary<string, OwnerLayoutMetadata> metadata)
    {
        Dictionary<ulong, ulong> expected = scriptTypes.Concat(referenceTypes).ToDictionary(
            type => type.TypeId,
            type => metadata[type.FullName].LayoutId);
        if (expected.Count == 0)
            return;
        TypeDefinition[] owners = new[]
        {
            module.GetType("Acacia.Engine.ScriptRegistration"),
            module.GetType("Acacia.Engine.GeneratedReferenceFactoryRegistration"),
        }.OfType<TypeDefinition>().ToArray();
        if (owners.Length == 0)
        {
            throw new WeaverException(
                $"assembly '{module.Assembly.Name.Name}' omits Weaver-owned generated layout placeholders.");
        }
        var getters = new Dictionary<ulong, MethodDefinition>();
        foreach (PropertyDefinition property in owners.SelectMany(owner => owner.Properties)
                     .Where(property => property.Name.StartsWith("Type_", StringComparison.Ordinal)))
        {
            const string prefix = "Type_";
            if (!property.Name.StartsWith(prefix, StringComparison.Ordinal) ||
                property.Name.Length != prefix.Length + 16 ||
                !ulong.TryParse(
                    property.Name[prefix.Length..],
                    System.Globalization.NumberStyles.AllowHexSpecifier,
                    System.Globalization.CultureInfo.InvariantCulture,
                    out ulong typeId) ||
                property.GetMethod is null || property.SetMethod is not null ||
                property.PropertyType.MetadataType != MetadataType.UInt64)
            {
                throw new WeaverException(
                    $"generated registration contains malformed layout placeholder " +
                    $"property '{property.Name}'.");
            }
            if (!expected.ContainsKey(typeId))
            {
                throw new WeaverException(
                    $"generated registration placeholder '{property.Name}' has no exact manifest owner.");
            }
            if (!getters.TryAdd(typeId, property.GetMethod))
            {
                throw new WeaverException(
                    $"generated registration repeats type ID 0x{typeId:X16}.");
            }
        }
        ulong[] missing = expected.Keys.Except(getters.Keys).Order().ToArray();
        if (missing.Length != 0)
        {
            throw new WeaverException(
                $"generated registration omits layout placeholders for: " +
                string.Join(", ", missing.Select(typeId => $"0x{typeId:X16}")) + ".");
        }

        ValidateGeneratedRegistrationCalls(module, getters);
        foreach ((ulong typeId, MethodDefinition getter) in getters)
        {
            if (!IsZeroLayoutPlaceholder(getter))
            {
                throw new WeaverException(
                    $"generated registration placeholder 'Type_{typeId:X16}' is not untouched zero.");
            }
            getter.Body.Instructions.Clear();
            getter.Body.ExceptionHandlers.Clear();
            getter.Body.Variables.Clear();
            ILProcessor il = getter.Body.GetILProcessor();
            il.Emit(OpCodes.Ldc_I8, unchecked((long)expected[typeId]));
            il.Emit(OpCodes.Ret);
        }
    }

    private static bool IsZeroLayoutPlaceholder(MethodDefinition getter)
    {
        if (!getter.IsStatic || getter.Parameters.Count != 0 || !getter.HasBody ||
            getter.Body.ExceptionHandlers.Count != 0 || getter.Body.Variables.Count != 0)
        {
            return false;
        }
        Instruction[] instructions = getter.Body.Instructions
            .Where(instruction => instruction.OpCode != OpCodes.Nop)
            .ToArray();
        if (instructions.Length == 2)
        {
            return instructions[0].OpCode == OpCodes.Ldc_I8 &&
                instructions[0].Operand is long value && value == 0 &&
                instructions[1].OpCode == OpCodes.Ret;
        }
        return instructions.Length == 3 &&
            instructions[0].OpCode == OpCodes.Ldc_I4_0 &&
            instructions[1].OpCode.Code is Code.Conv_I8 or Code.Conv_U8 &&
            instructions[2].OpCode == OpCodes.Ret;
    }

    private static void ValidateGeneratedRegistrationCalls(
        ModuleDefinition module,
        IReadOnlyDictionary<ulong, MethodDefinition> getters)
    {
        Dictionary<MethodDefinition, ulong> typeIds = getters.ToDictionary(
            pair => pair.Value,
            pair => pair.Key);
        var usage = getters.Keys.ToDictionary(typeId => typeId, _ => 0);
        bool hasGeneratedRegistration = false;
        foreach (MethodDefinition method in module.GetTypes().SelectMany(type => type.Methods))
        {
            if (!method.HasBody || method.DeclaringType.FullName is not
                "Acacia.Engine.ScriptRegistration" and not
                "Acacia.Engine.GeneratedReferenceFactoryRegistration")
                continue;
            if (method.Name is "RegisterAll" or "RegisterManagedFactories")
                hasGeneratedRegistration = true;
            Mono.Collections.Generic.Collection<Instruction> instructions = method.Body.Instructions;
            for (int index = 0; index < instructions.Count; index++)
            {
                if (!IsLayoutRegistrationCall(instructions[index]))
                    continue;
                int getterIndex = FindLayoutGetter(instructions, index, typeIds, out ulong typeId);
                if (getterIndex < 1 || instructions[getterIndex - 1].OpCode != OpCodes.Ldc_I8 ||
                    instructions[getterIndex - 1].Operand is not long rawTypeId ||
                    unchecked((ulong)rawTypeId) != typeId)
                {
                    throw new WeaverException(
                        $"generated registration '{method.FullName}' does not pair its type ID with " +
                        "the exact Weaver-owned layout placeholder.");
                }
                usage[typeId]++;
            }
        }
        ulong[] unused = hasGeneratedRegistration
            ? usage.Where(pair => pair.Value == 0).Select(pair => pair.Key).Order().ToArray()
            : [];
        if (unused.Length != 0)
        {
            throw new WeaverException(
                "generated layout placeholders are not consumed by registration calls: " +
                string.Join(", ", unused.Select(typeId => $"0x{typeId:X16}")) + ".");
        }
    }

    private static bool IsLayoutRegistrationCall(Instruction instruction)
    {
        if (instruction.OpCode.Code is not Code.Call and not Code.Callvirt ||
            instruction.Operand is not MethodReference method)
        {
            return false;
        }
        return method.DeclaringType.FullName switch
        {
            "Acacia.Engine.ScriptRuntime" => method.Name is
                "RegisterScript" or "RegisterManagedScriptFactory",
            "Acacia.Engine.ScriptReferenceRuntime" => method.Name == "RegisterFactory",
            _ => false,
        };
    }

    private static int FindLayoutGetter(
        Mono.Collections.Generic.Collection<Instruction> instructions,
        int registrationIndex,
        IReadOnlyDictionary<MethodDefinition, ulong> typeIds,
        out ulong typeId)
    {
        int lowerBound = Math.Max(0, registrationIndex - 32);
        for (int index = registrationIndex - 1; index >= lowerBound; index--)
        {
            if (instructions[index].OpCode.Code is not Code.Call and not Code.Callvirt ||
                instructions[index].Operand is not MethodReference method)
            {
                continue;
            }
            MethodDefinition? definition;
            try
            {
                definition = method.Resolve();
            }
            catch (AssemblyResolutionException)
            {
                definition = null;
            }
            if (definition is not null && typeIds.TryGetValue(definition, out typeId))
                return index;
            break;
        }
        typeId = 0;
        return -1;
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

    private static void AddDispatchedConstantOverride(
        ModuleDefinition module,
        TypeDefinition type,
        MethodDefinition baseGetter,
        IReadOnlyList<(TypeReference ClosedType, ulong LayoutId)> variants)
    {
        if (type.Methods.Any(method =>
                method.Name == baseGetter.Name && method.Parameters.Count == 0))
        {
            throw new WeaverException(
                $"type '{type.FullName}' collides with Weaver-owned layout metadata.");
        }
        var getter = new MethodDefinition(
            baseGetter.Name,
            MethodAttributes.Family | MethodAttributes.Virtual | MethodAttributes.HideBySig |
                MethodAttributes.SpecialName,
            module.TypeSystem.UInt64);
        getter.Overrides.Add(module.ImportReference(baseGetter));
        ILProcessor il = getter.Body.GetILProcessor();
        foreach ((TypeReference closedType, ulong layoutId) in variants)
        {
            Instruction mismatch = il.Create(OpCodes.Nop);
            EmitExactRuntimeTypeTest(module, il, closedType, mismatch);
            il.Emit(OpCodes.Ldc_I8, unchecked((long)layoutId));
            il.Emit(OpCodes.Ret);
            il.Append(mismatch);
        }
        EmitUnsupportedWovenLayout(module, il, type, "script packet");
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
        EmitUnsupportedWovenLayout(module, il, type, "reference");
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
