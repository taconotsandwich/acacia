using System.Buffers.Binary;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Weaver;

internal static class ShippedMetadataCanonicalizer
{
    private const byte ReferenceRidTag = 20;
    private const byte AggregateTag = 19;

    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNameCaseInsensitive = false,
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
    };

    internal static CanonicalAssemblyMetadata Parse(string json, string assemblyIdentity)
    {
        ManifestDocument manifest;
        try
        {
            manifest = JsonSerializer.Deserialize<ManifestDocument>(json, JsonOptions)
                ?? throw new WeaverException(
                    $"assembly '{assemblyIdentity}' has an empty ECS field manifest.");
        }
        catch (JsonException error)
        {
            throw new WeaverException(
                $"assembly '{assemblyIdentity}' has an invalid ECS field manifest: {error.Message}",
                error);
        }

        if (manifest.SchemaVersion != 6)
        {
            throw new WeaverException(
                $"assembly '{assemblyIdentity}' has unsupported ECS field manifest schema " +
                $"version {manifest.SchemaVersion}; expected 6.");
        }

        ManifestType[] scriptTypes = manifest.Types
            ?? throw new WeaverException(
                $"assembly '{assemblyIdentity}' ECS field manifest omits types.");
        ManifestType[] referenceTypes = manifest.ReferenceTypes
            ?? throw new WeaverException(
                $"assembly '{assemblyIdentity}' ECS field manifest omits referenceTypes.");

        var contracts = new Dictionary<string, Dictionary<string, CanonicalReferenceImplementer>>(
            StringComparer.Ordinal);
        var typeIds = new Dictionary<ulong, string>();
        var typeNames = new HashSet<string>(StringComparer.Ordinal);
        CanonicalTypeMetadata[] canonicalScripts = scriptTypes
            .Select(type => CanonicalizeType(
                type,
                false,
                assemblyIdentity,
                contracts,
                typeIds,
                typeNames))
            .OrderBy(type => type.FullName, StringComparer.Ordinal)
            .ToArray();
        CanonicalTypeMetadata[] canonicalReferences = referenceTypes
            .Select(type => CanonicalizeType(
                type,
                true,
                assemblyIdentity,
                contracts,
                typeIds,
                typeNames))
            .OrderBy(type => type.FullName, StringComparer.Ordinal)
            .ToArray();

        CanonicalReferenceContract[] canonicalContracts = contracts
            .OrderBy(pair => pair.Key, StringComparer.Ordinal)
            .Select(pair => new CanonicalReferenceContract(
                pair.Key,
                pair.Value.Values.OrderBy(
                    implementer => implementer.FullName,
                    StringComparer.Ordinal).ToArray()))
            .ToArray();

        return new CanonicalAssemblyMetadata(
            canonicalScripts,
            canonicalReferences,
            canonicalContracts);
    }

    private static CanonicalTypeMetadata CanonicalizeType(
        ManifestType source,
        bool isReferenceType,
        string assemblyIdentity,
        Dictionary<string, Dictionary<string, CanonicalReferenceImplementer>> contracts,
        Dictionary<ulong, string> typeIds,
        HashSet<string> typeNames)
    {
        string fullName = RequireText(source.FullName, "type fullName", assemblyIdentity);
        if (!typeNames.Add(fullName))
            throw new WeaverException($"assembly '{assemblyIdentity}' repeats type '{fullName}'.");
        if (source.TypeId == 0)
            throw new WeaverException($"type '{fullName}' uses reserved type ID zero.");
        ulong expectedCanonicalTypeId = XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));
        if (!isReferenceType && source.TypeId != expectedCanonicalTypeId)
        {
            throw new WeaverException(
                $"script type '{fullName}' has type ID 0x{source.TypeId:X16}, expected " +
                $"canonical ID 0x{expectedCanonicalTypeId:X16}.");
        }
        RegisterTypeId(typeIds, source.TypeId, fullName);
        if (isReferenceType)
        {
            if (source.FactoryEligible != true)
                throw new WeaverException($"reference type '{fullName}' is not factory eligible.");
            if (source.TypeId != expectedCanonicalTypeId)
            {
                throw new WeaverException(
                    $"reference type '{fullName}' has type ID 0x{source.TypeId:X16}, " +
                    $"expected canonical ID 0x{expectedCanonicalTypeId:X16}.");
            }
        }
        else if (source.FactoryEligible is not null)
        {
            throw new WeaverException($"script type '{fullName}' unexpectedly declares factoryEligible.");
        }

        string[] typeAliases = source.TypeAliases
            ?? throw new WeaverException($"type '{fullName}' omits typeAliases.");
        ulong[] typeAliasIds = typeAliases
            .Select(alias => RequireText(alias, $"type alias for '{fullName}'", assemblyIdentity))
            .Distinct(StringComparer.Ordinal)
            .Select(alias => XxHash64.Hash(Encoding.UTF8.GetBytes(alias)))
            .OrderBy(id => id)
            .ToArray();
        if (typeAliasIds.Length != typeAliases.Length)
            throw new WeaverException($"type '{fullName}' repeats a type alias.");
        foreach (ulong aliasId in typeAliasIds)
            RegisterTypeId(typeIds, aliasId, $"{fullName} alias");

        ManifestFixedField[] sourceFixed = source.FixedFields
            ?? throw new WeaverException($"type '{fullName}' omits fixedFields.");
        ManifestDynamicField[] sourceDynamic = source.DynamicFields
            ?? throw new WeaverException($"type '{fullName}' omits dynamicFields.");
        _ = source.AggregateFields
            ?? throw new WeaverException($"type '{fullName}' omits aggregateFields.");

        CanonicalFixedField[] fixedFields = sourceFixed.Select(field => CanonicalizeFixedField(
            field,
            fullName,
            assemblyIdentity,
            contracts)).ToArray();
        CanonicalDynamicField[] dynamicFields = sourceDynamic.Select(field => CanonicalizeDynamicField(
            field,
            fullName,
            assemblyIdentity,
            contracts)).ToArray();
        if (isReferenceType &&
            (fixedFields.Any(field => field.Replicated) ||
             dynamicFields.Any(field => field.Replicated)))
        {
            throw new WeaverException(
                $"reference type '{fullName}' cannot declare owner replication policy.");
        }
        ValidateAcceptedNames(fullName, fixedFields, dynamicFields);

        CanonicalStructLayout layout = ComputeLayout(fixedFields);
        (ulong fingerprint, byte[] signature) = isReferenceType
            ? ComputeReferenceFingerprint(fullName, fixedFields, dynamicFields, layout)
            : ComputeScriptFingerprint(fullName, fixedFields, dynamicFields, layout);
        ulong networkSchemaId = isReferenceType
            ? 0
            : ComputeNetworkSchemaId(fullName, dynamicFields, layout);
        string fieldTable = BuildFieldTable(fixedFields, dynamicFields, layout);
        return new CanonicalTypeMetadata(
            fullName,
            source.TypeId,
            typeAliasIds,
            fixedFields,
            dynamicFields,
            layout,
            fingerprint,
            networkSchemaId,
            signature,
            fieldTable,
            isReferenceType);
    }

    private static CanonicalFixedField CanonicalizeFixedField(
        ManifestFixedField source,
        string owner,
        string assemblyIdentity,
        Dictionary<string, Dictionary<string, CanonicalReferenceImplementer>> contracts)
    {
        string name = RequireText(source.Name, $"fixed field name in '{owner}'", assemblyIdentity);
        string rustType = RequireText(
            source.RustType,
            $"fixed field '{owner}.{name}' rustType",
            assemblyIdentity);
        if (source.Size <= 0)
            throw new WeaverException($"fixed field '{owner}.{name}' has invalid size {source.Size}.");
        if (source.Align <= 0 || !IsPowerOfTwo(source.Align))
            throw new WeaverException($"fixed field '{owner}.{name}' has invalid alignment {source.Align}.");
        byte tag = CheckedByte(source.TypeTag, $"fixed field '{owner}.{name}' typeTag");
        (string expectedRustType, int expectedSize, int expectedAlign) = tag switch
        {
            0 => ("f32", 4, 4),
            1 => ("i32", 4, 4),
            2 => ("u8", 1, 1),
            3 => ("f64", 8, 8),
            4 => ("i64", 8, 8),
            5 => ("i16", 2, 2),
            6 => ("u32", 4, 4),
            7 => ("u64", 8, 8),
            8 => ("[f32; 2]", 8, 4),
            9 => ("[f32; 3]", 12, 4),
            10 or 11 => ("[f32; 4]", 16, 4),
            12 => ("u8", 1, 1),
            14 => ("i8", 1, 1),
            15 or 16 => ("u16", 2, 2),
            17 or 18 => ("[u8; 16]", 16, 1),
            20 => ("u64", 8, 8),
            _ => throw new WeaverException(
                $"fixed field '{owner}.{name}' has unsupported type tag {tag}."),
        };
        if (!string.Equals(rustType, expectedRustType, StringComparison.Ordinal) ||
            source.Size != expectedSize || source.Align != expectedAlign)
        {
            throw new WeaverException(
                $"fixed field '{owner}.{name}' tag {tag} requires rustType '{expectedRustType}', " +
                $"size {expectedSize}, and alignment {expectedAlign}.");
        }
        string[] aliases = CanonicalAliases(source.Aliases, name, owner);
        ValidateMemberPath(source.MemberPath, name, owner);
        CanonicalReferenceContract? contract = CanonicalizeContract(
            source.ReferenceContract,
            tag == ReferenceRidTag,
            $"fixed field '{owner}.{name}'",
            contracts);
        ValidateReplicationPolicy(owner, name, source.Replicated, source.Predict);
        return new CanonicalFixedField(
            name,
            rustType,
            source.Size,
            source.Align,
            tag,
            source.Replicated,
            source.Predict,
            aliases,
            source.DefaultValue.Clone(),
            contract);
    }

    private static CanonicalDynamicField CanonicalizeDynamicField(
        ManifestDynamicField source,
        string owner,
        string assemblyIdentity,
        Dictionary<string, Dictionary<string, CanonicalReferenceImplementer>> contracts)
    {
        string name = RequireText(source.Name, $"dynamic field name in '{owner}'", assemblyIdentity);
        byte kind = CheckedByte(source.Kind, $"dynamic field '{owner}.{name}' kind");
        if (kind > 4)
            throw new WeaverException($"dynamic field '{owner}.{name}' has unsupported kind {kind}.");
        byte elementTag = CheckedByte(source.ElementTag, $"dynamic field '{owner}.{name}' elementTag");
        byte keyTag = CheckedByte(source.KeyTag, $"dynamic field '{owner}.{name}' keyTag");
        byte valueTag = CheckedByte(source.ValueTag, $"dynamic field '{owner}.{name}' valueTag");
        string[] aliases = CanonicalAliases(source.Aliases, name, owner);
        ValidateMemberPath(source.MemberPath, name, owner);
        CanonicalAggregateLeaf[] elementLayout = CanonicalizeLayout(
            source.ElementLayout,
            owner,
            name,
            "element",
            contracts);
        CanonicalAggregateLeaf[] keyLayout = CanonicalizeLayout(
            source.KeyLayout,
            owner,
            name,
            "key",
            contracts);
        CanonicalAggregateLeaf[] valueLayout = CanonicalizeLayout(
            source.ValueLayout,
            owner,
            name,
            "value",
            contracts);
        ValidateDynamicFieldRoles(
            owner,
            name,
            kind,
            elementTag,
            keyTag,
            valueTag,
            elementLayout,
            keyLayout,
            valueLayout);
        bool hasDirectReference = kind switch
        {
            0 => valueTag == ReferenceRidTag,
            1 or 2 or 4 => elementTag == ReferenceRidTag,
            3 => valueTag == ReferenceRidTag,
            _ => false,
        };
        if (kind == 3 &&
            (keyTag == ReferenceRidTag ||
             keyTag == AggregateTag && keyLayout.Any(leaf => leaf.Tag == ReferenceRidTag)))
        {
            throw new WeaverException($"dynamic field '{owner}.{name}' contains a RID dictionary key.");
        }
        CanonicalReferenceContract? contract = CanonicalizeContract(
            source.ReferenceContract,
            hasDirectReference,
            $"dynamic field '{owner}.{name}'",
            contracts);
        ValidateReplicationPolicy(owner, name, source.Replicated, source.Predict);
        return new CanonicalDynamicField(
            name,
            kind,
            elementTag,
            keyTag,
            valueTag,
            source.Replicated,
            source.Predict,
            aliases,
            source.DefaultValue.Clone(),
            contract,
            elementLayout,
            keyLayout,
            valueLayout);
    }

    private static CanonicalAggregateLeaf[] CanonicalizeLayout(
        ManifestAggregateLeaf[]? source,
        string owner,
        string field,
        string role,
        Dictionary<string, Dictionary<string, CanonicalReferenceImplementer>> contracts)
    {
        if (source is null)
            throw new WeaverException($"dynamic field '{owner}.{field}' omits {role}Layout.");
        var paths = new HashSet<string>(StringComparer.Ordinal);
        var result = new CanonicalAggregateLeaf[source.Length];
        for (int index = 0; index < source.Length; index++)
        {
            ManifestAggregateLeaf leaf = source[index];
            string path = leaf.Path
                ?? throw new WeaverException(
                    $"dynamic field '{owner}.{field}' has a {role} leaf without a path.");
            string[] segments = path.Split('.');
            if (segments.Length == 0 || segments.Any(string.IsNullOrEmpty))
            {
                throw new WeaverException(
                    $"dynamic field '{owner}.{field}' has an invalid {role} leaf path.");
            }
            if (!paths.Add(path))
            {
                throw new WeaverException(
                    $"dynamic field '{owner}.{field}' repeats {role} leaf '{path}'.");
            }
            byte tag = CheckedByte(
                leaf.Tag,
                $"dynamic field '{owner}.{field}' {role} leaf '{path}' tag");
            string[] aliases = CanonicalAliases(leaf.Aliases, path, $"{owner}.{field}");
            CanonicalReferenceContract? contract = CanonicalizeContract(
                leaf.ReferenceContract,
                tag == ReferenceRidTag,
                $"dynamic field '{owner}.{field}' {role} leaf '{path}'",
                contracts);
            result[index] = new CanonicalAggregateLeaf(path, tag, aliases, contract);
        }
        return result;
    }

    private static void ValidateDynamicFieldRoles(
        string owner,
        string name,
        byte kind,
        byte elementTag,
        byte keyTag,
        byte valueTag,
        IReadOnlyList<CanonicalAggregateLeaf> elementLayout,
        IReadOnlyList<CanonicalAggregateLeaf> keyLayout,
        IReadOnlyList<CanonicalAggregateLeaf> valueLayout)
    {
        string context = $"dynamic field '{owner}.{name}'";
        switch (kind)
        {
            case 0:
                RequireUnusedDynamicRole(elementTag, elementLayout, context, "element");
                RequireUnusedDynamicRole(keyTag, keyLayout, context, "key");
                ValidateDynamicRole(valueTag, valueLayout, context, "value");
                if (valueTag == ReferenceRidTag)
                {
                    throw new WeaverException(
                        $"{context} cannot use a direct reference RID scalar.");
                }
                break;
            case 1:
            case 2:
            case 4:
                ValidateDynamicRole(elementTag, elementLayout, context, "element");
                RequireUnusedDynamicRole(keyTag, keyLayout, context, "key");
                RequireUnusedDynamicRole(valueTag, valueLayout, context, "value");
                break;
            case 3:
                RequireUnusedDynamicRole(elementTag, elementLayout, context, "element");
                if (!IsSupportedDictionaryKeyTag(keyTag, keyLayout))
                {
                    throw new WeaverException(
                        $"{context} uses unsupported dictionary key tag {keyTag}.");
                }
                ValidateDynamicRole(keyTag, keyLayout, context, "key");
                ValidateDynamicRole(valueTag, valueLayout, context, "value");
                break;
            default:
                throw new WeaverException($"{context} has unsupported kind {kind}.");
        }
    }

    private static void RequireUnusedDynamicRole(
        byte tag,
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        string context,
        string role)
    {
        if (tag != 0 || layout.Count != 0)
        {
            throw new WeaverException(
                $"{context} must set unused {role} tag to 0 and its layout empty, " +
                $"found tag {tag} with {layout.Count} leaves.");
        }
    }

    private static void ValidateDynamicRole(
        byte tag,
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        string context,
        string role)
    {
        if (tag == AggregateTag)
        {
            if (layout.Count == 0)
            {
                throw new WeaverException(
                    $"{context} uses invalid {role} role: aggregate tag 19 requires a nonempty layout.");
            }
            ValidateAggregateLayout(layout, context, role);
            return;
        }
        if (layout.Count != 0)
        {
            throw new WeaverException(
                $"{context} uses invalid {role} role: non-aggregate tag {tag} requires an empty layout.");
        }
        if (!IsSupportedDynamicScalarTag(tag))
            throw new WeaverException($"{context} uses invalid {role} role: unsupported tag {tag}.");
    }

    private static bool IsSupportedDynamicScalarTag(byte tag) =>
        tag <= 18 || tag == ReferenceRidTag;

    private static bool IsSupportedDictionaryKeyTag(
        byte tag,
        IReadOnlyList<CanonicalAggregateLeaf> layout) =>
        tag == AggregateTag && layout.Count != 0 ||
        IsSupportedDynamicScalarTag(tag) && tag is not 17 and not 18 and not ReferenceRidTag;

    private static void ValidateAggregateLayout(
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        string context,
        string role)
    {
        var accepted = new List<string>();
        foreach (CanonicalAggregateLeaf leaf in layout)
        {
            if (!IsSupportedDynamicScalarTag(leaf.Tag))
            {
                throw new WeaverException(
                    $"{context} {role} leaf '{leaf.Path}' uses unsupported scalar tag {leaf.Tag}.");
            }
            foreach (string path in new[] { leaf.Path }.Concat(leaf.Aliases))
            {
                if (!IsValidDottedPath(path))
                {
                    throw new WeaverException(
                        $"{context} has invalid {role} aggregate path '{path}'.");
                }
                foreach (string existing in accepted)
                {
                    if (string.Equals(existing, path, StringComparison.Ordinal) ||
                        IsDottedPathPrefix(existing, path) ||
                        IsDottedPathPrefix(path, existing))
                    {
                        throw new WeaverException(
                            $"{context} {role} aggregate paths '{existing}' and '{path}' collide.");
                    }
                }
                accepted.Add(path);
            }
        }
    }

    private static bool IsValidDottedPath(string path) =>
        path.Length != 0 && path.Split('.').All(segment => segment.Length != 0);

    private static bool IsDottedPathPrefix(string prefix, string path) =>
        path.Length > prefix.Length &&
        path.StartsWith(prefix, StringComparison.Ordinal) &&
        path[prefix.Length] == '.';

    private static CanonicalReferenceContract? CanonicalizeContract(
        ManifestReferenceContract? source,
        bool required,
        string context,
        Dictionary<string, Dictionary<string, CanonicalReferenceImplementer>> contracts)
    {
        if (!required)
        {
            if (source is not null)
                throw new WeaverException($"{context} has a reference contract on a non-RID role.");
            return null;
        }
        if (source is null)
            throw new WeaverException($"{context} is a RID role without a reference contract.");
        string declaredType = source.DeclaredType
            ?? throw new WeaverException($"{context} reference contract omits declaredType.");
        if (declaredType.Length == 0)
            throw new WeaverException($"{context} reference contract has an empty declaredType.");
        ManifestReferenceImplementer[] sourceImplementers = source.Implementers
            ?? throw new WeaverException($"{context} reference contract omits implementers.");
        if (!contracts.TryGetValue(declaredType, out var merged))
        {
            merged = new Dictionary<string, CanonicalReferenceImplementer>(StringComparer.Ordinal);
            contracts.Add(declaredType, merged);
        }
        var local = new Dictionary<string, CanonicalReferenceImplementer>(StringComparer.Ordinal);
        foreach (ManifestReferenceImplementer sourceImplementer in sourceImplementers)
        {
            string fullName = sourceImplementer.FullName
                ?? throw new WeaverException($"{context} reference implementer omits fullName.");
            ulong expectedTypeId = XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));
            if (sourceImplementer.TypeId != expectedTypeId)
            {
                throw new WeaverException(
                    $"{context} reference implementer '{fullName}' has type ID " +
                    $"0x{sourceImplementer.TypeId:X16}, expected 0x{expectedTypeId:X16}.");
            }
            var canonical = new CanonicalReferenceImplementer(fullName, sourceImplementer.TypeId);
            if (!local.TryAdd(fullName, canonical))
                throw new WeaverException($"{context} repeats reference implementer '{fullName}'.");
            if (merged.TryGetValue(fullName, out CanonicalReferenceImplementer? existing) &&
                existing.TypeId != canonical.TypeId)
            {
                throw new WeaverException(
                    $"reference contract '{declaredType}' disagrees on implementer '{fullName}'.");
            }
            merged[fullName] = canonical;
        }
        return new CanonicalReferenceContract(
            declaredType,
            local.Values.OrderBy(value => value.FullName, StringComparer.Ordinal).ToArray());
    }

    private static CanonicalStructLayout ComputeLayout(IReadOnlyList<CanonicalFixedField> fields)
    {
        int offset = 0;
        int alignment = 1;
        var layouts = new List<CanonicalFieldLayout>(fields.Count);
        foreach (CanonicalFixedField field in fields)
        {
            alignment = Math.Max(alignment, field.Align);
            int padding = (field.Align - offset % field.Align) % field.Align;
            offset = checked(offset + padding);
            layouts.Add(new CanonicalFieldLayout(offset, field));
            offset = checked(offset + field.Size);
        }
        int tailPadding = (alignment - offset % alignment) % alignment;
        return new CanonicalStructLayout(
            checked(offset + tailPadding),
            alignment,
            layouts);
    }

    private static (ulong Id, byte[] Signature) ComputeScriptFingerprint(
        string fullName,
        IReadOnlyList<CanonicalFixedField> fixedFields,
        IReadOnlyList<CanonicalDynamicField> dynamicFields,
        CanonicalStructLayout layout)
    {
        var bytes = new List<byte>();
        PushString(bytes, "acacia-script-packet-layout-v1");
        bytes.Add(0);
        PushUInt32(bytes, checked((uint)layout.Size));
        PushUInt32(bytes, checked((uint)layout.Alignment));
        CanonicalFieldLayout[] orderedFixed = layout.Fields
            .OrderBy(field => field.Offset)
            .ThenBy(field => field.Field.Name, StringComparer.Ordinal)
            .ThenBy(field => field.Field.TypeTag)
            .ToArray();
        PushUInt32(bytes, checked((uint)orderedFixed.Length));
        foreach (CanonicalFieldLayout field in orderedFixed)
        {
            PushString(bytes, field.Field.Name);
            bytes.Add(field.Field.TypeTag);
            PushUInt16(bytes, checked((ushort)field.Offset));
            PushUInt32(bytes, checked((uint)field.Field.Size));
            if (field.Field.TypeTag == ReferenceRidTag)
                PushPacketRole(bytes, 0, string.Empty);
        }
        CanonicalDynamicField[] orderedDynamic = dynamicFields
            .OrderBy(field => field.Name, StringComparer.Ordinal)
            .ToArray();
        PushUInt32(bytes, checked((uint)orderedDynamic.Length));
        foreach (CanonicalDynamicField field in orderedDynamic)
            PushPacketDynamicLayout(bytes, field);
        return FinishFingerprint(bytes, fullName, "script");
    }

    private static (ulong Id, byte[] Signature) ComputeReferenceFingerprint(
        string fullName,
        IReadOnlyList<CanonicalFixedField> fixedFields,
        IReadOnlyList<CanonicalDynamicField> dynamicFields,
        CanonicalStructLayout layout)
    {
        var bytes = new List<byte>();
        PushString(bytes, "acacia-reference-layout-v1");
        PushUInt32(bytes, checked((uint)layout.Size));
        PushUInt32(bytes, checked((uint)layout.Alignment));
        CanonicalFieldLayout[] orderedFixed = layout.Fields
            .OrderBy(field => field.Offset)
            .ThenBy(field => field.Field.Name, Utf8OrdinalComparer.Instance)
            .ThenBy(field => field.Field.TypeTag)
            .ToArray();
        PushUInt32(bytes, checked((uint)orderedFixed.Length));
        foreach (CanonicalFieldLayout field in orderedFixed)
        {
            PushString(bytes, field.Field.Name);
            bytes.Add(field.Field.TypeTag);
            PushUInt16(bytes, checked((ushort)field.Offset));
            if (field.Field.TypeTag == ReferenceRidTag)
                PushString(bytes, RequireContract(field.Field.ReferenceContract, field.Field.Name));
        }
        CanonicalDynamicField[] orderedDynamic = dynamicFields
            .OrderBy(field => field.Name, Utf8OrdinalComparer.Instance)
            .ToArray();
        PushUInt32(bytes, checked((uint)orderedDynamic.Length));
        foreach (CanonicalDynamicField field in orderedDynamic)
            PushReferenceDynamicLayout(bytes, field);
        return FinishFingerprint(bytes, fullName, "reference");
    }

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
        PushString(bytes, "acacia-script-network-schema-v1");
        PushUInt32(bytes, checked((uint)selectedCount));
        uint fieldId = 1;
        foreach (CanonicalFieldLayout field in fixedFields)
        {
            if (field.Field.Replicated)
            {
                PushUInt32(bytes, fieldId);
                bytes.Add(0);
                bytes.Add(ReplicationPolicyByte(field.Field.Replicated, field.Field.Predict));
                bytes.Add(field.Field.TypeTag);
                if (field.Field.TypeTag == ReferenceRidTag)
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
                bytes.Add(ReplicationPolicyByte(field.Replicated, field.Predict));
                bytes.Add(field.Kind);
                bytes.Add(field.ElementTag);
                bytes.Add(field.KeyTag);
                bytes.Add(field.ValueTag);
                PushNetworkAggregateLayout(bytes, field.ElementLayout, mergedContracts);
                PushNetworkAggregateLayout(bytes, field.KeyLayout, mergedContracts);
                PushNetworkAggregateLayout(bytes, field.ValueLayout, mergedContracts);
                switch (field.Kind)
                {
                    case 0 when field.ValueTag == ReferenceRidTag:
                    case 3 when field.ValueTag == ReferenceRidTag:
                        PushNetworkContract(
                            bytes,
                            field.ReferenceContract,
                            field.Name,
                            mergedContracts);
                        break;
                    case 1 or 2 or 4 when field.ElementTag == ReferenceRidTag:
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
            if (leaf.Tag == ReferenceRidTag)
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
        bool predict)
    {
        if (predict && !replicated)
        {
            throw new WeaverException(
                $"field '{owner}.{field}' enables prediction without replication.");
        }
    }

    private static byte ReplicationPolicyByte(bool replicated, bool predict) =>
        checked((byte)((replicated ? 1 : 0) | (predict ? 2 : 0)));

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
        foreach ((string name, IReadOnlyList<string> aliases) in fixedFields
                     .Select(field => (field.Name, field.Aliases))
                     .Concat(dynamicFields.Select(field => (field.Name, field.Aliases))))
        {
            if (!accepted.Add(name))
                throw new WeaverException($"type '{owner}' repeats field name or alias '{name}'.");
            foreach (string alias in aliases)
            {
                if (!accepted.Add(alias))
                    throw new WeaverException($"type '{owner}' repeats field name or alias '{alias}'.");
            }
        }
    }

    private static string[] CanonicalAliases(string[]? aliases, string canonical, string owner)
    {
        if (aliases is null)
            throw new WeaverException($"field '{owner}.{canonical}' omits aliases.");
        string[] sorted = aliases.OrderBy(alias => alias, StringComparer.Ordinal).ToArray();
        for (int index = 0; index < sorted.Length; index++)
        {
            if (string.IsNullOrEmpty(sorted[index]))
                throw new WeaverException($"field '{owner}.{canonical}' has an empty alias.");
            if (sorted[index] == canonical || index > 0 && sorted[index] == sorted[index - 1])
                throw new WeaverException($"field '{owner}.{canonical}' repeats alias '{sorted[index]}'.");
        }
        return sorted;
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
