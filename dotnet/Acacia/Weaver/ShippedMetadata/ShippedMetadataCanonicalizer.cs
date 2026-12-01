using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Weaver;

internal static partial class ShippedMetadataCanonicalizer
{
    private const int EcsManifestSchemaV1 = 1;
    private const byte ReferenceRidTag = 20;
    private const byte AggregateTag = 19;
    private const string ReservedScriptMetadataPath = "__acacia";

    internal static ulong FieldlessScriptLayoutId { get; } = ComputeScriptFingerprint(
        "<fieldless>",
        [],
        [],
        new CanonicalStructLayout(0, 1, [])).Id;

    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNameCaseInsensitive = false,
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
    };

    internal static CanonicalAssemblyMetadata Parse(
        string json,
        string assemblyIdentity,
        bool enforceShippedContracts = true)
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
            throw new WeaverException(FormatJsonError(assemblyIdentity, error), error);
        }

        if (manifest.SchemaVersion != EcsManifestSchemaV1)
        {
            throw new WeaverException(
                $"assembly '{assemblyIdentity}' ECS field manifest: unsupported version " +
                $"{manifest.SchemaVersion}; expected {EcsManifestSchemaV1}.");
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
                enforceShippedContracts,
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
                enforceShippedContracts,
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

    private static string FormatJsonError(string assemblyIdentity, JsonException error)
    {
        const string unmappedPrefix = "The JSON property '";
        if (error.Message.StartsWith(unmappedPrefix, StringComparison.Ordinal))
        {
            int endQuote = error.Message.IndexOf('\'', unmappedPrefix.Length);
            if (endQuote > unmappedPrefix.Length)
            {
                string property = error.Message[unmappedPrefix.Length..endQuote];
                return $"assembly '{assemblyIdentity}' ECS field manifest contains unexpected " +
                       $"property '{property}': {error.Message}";
            }
        }
        const string missingMarker = "missing required properties including: '";
        int missingIndex = error.Message.IndexOf(missingMarker, StringComparison.Ordinal);
        if (missingIndex >= 0)
        {
            int nameStart = missingIndex + missingMarker.Length;
            int endQuote = error.Message.IndexOf('\'', nameStart);
            if (endQuote > nameStart)
            {
                string property = error.Message[nameStart..endQuote];
                return $"assembly '{assemblyIdentity}' ECS field manifest is missing required " +
                       $"property '{property}': {error.Message}";
            }
        }
        return $"assembly '{assemblyIdentity}' has an invalid ECS field manifest: {error.Message}";
    }

    private static CanonicalTypeMetadata CanonicalizeType(
        ManifestType source,
        bool isReferenceType,
        bool enforceShippedContracts,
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
        if (!isReferenceType && enforceShippedContracts && source.TypeId != expectedCanonicalTypeId)
        {
            throw new WeaverException(
                $"script type '{fullName}' has type ID 0x{source.TypeId:X16}, expected " +
                $"canonical ID 0x{expectedCanonicalTypeId:X16}.");
        }
        RegisterTypeId(typeIds, source.TypeId, fullName);
        if (isReferenceType)
        {
            if (source.FactoryEligible != true)
            {
                throw new WeaverException(
                    $"reference type '{fullName}' property 'factoryEligible' must be true.");
            }
            if (source.TypeId != expectedCanonicalTypeId)
            {
                throw new WeaverException(
                    $"reference type '{fullName}' has type ID 0x{source.TypeId:X16}, " +
                    $"expected canonical ID 0x{expectedCanonicalTypeId:X16}.");
            }
        }
        else if (source.FactoryEligible is not null)
        {
            throw new WeaverException(
                $"script type '{fullName}' unexpectedly declares factoryEligible.");
        }

        ManifestFixedField[] sourceFixed = source.FixedFields
            ?? throw new WeaverException($"type '{fullName}' omits fixedFields.");
        ManifestDynamicField[] sourceDynamic = source.DynamicFields
            ?? throw new WeaverException($"type '{fullName}' omits dynamicFields.");
        ManifestAggregateField[] sourceAggregate = source.AggregateFields
            ?? throw new WeaverException($"type '{fullName}' omits aggregateFields.");

        CanonicalFixedField[] fixedFields = sourceFixed.Select(field => CanonicalizeFixedField(
            field,
            fullName,
            enforceShippedContracts,
            assemblyIdentity,
            contracts)).ToArray();
        CanonicalDynamicField[] dynamicFields = sourceDynamic.Select(field => CanonicalizeDynamicField(
            field,
            fullName,
            assemblyIdentity,
            contracts)).ToArray();
        CanonicalAggregateField[] aggregateFields = CanonicalizeAggregateFields(
            sourceAggregate,
            fullName,
            assemblyIdentity);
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
        (string fieldTable, Dictionary<string, uint> fieldIds) = BuildFieldTableAndIds(
            fullName,
            fixedFields,
            dynamicFields,
            layout);
        return new CanonicalTypeMetadata(
            fullName,
            source.TypeId,
            fixedFields,
            dynamicFields,
            aggregateFields,
            layout,
            fingerprint,
            networkSchemaId,
            signature,
            fieldTable,
            fieldIds,
            isReferenceType);
    }

    private static CanonicalFixedField CanonicalizeFixedField(
        ManifestFixedField source,
        string owner,
        bool enforceShippedContracts,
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
        if (source.DefaultValue.ValueKind == JsonValueKind.Undefined)
            throw new WeaverException($"fixed field '{owner}.{name}' omits defaultValue.");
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
        if ((enforceShippedContracts || tag == ReferenceRidTag) &&
            (!string.Equals(rustType, expectedRustType, StringComparison.Ordinal) ||
             source.Size != expectedSize || source.Align != expectedAlign))
        {
            throw new WeaverException(
                $"fixed field '{owner}.{name}' tag {tag} requires rustType '{expectedRustType}', " +
                $"size {expectedSize}, and alignment {expectedAlign}.");
        }
        IReadOnlyList<string> memberPath = ValidateMemberPath(source.MemberPath, name, owner);
        ValidateReferenceDefault(
            source.DefaultValue,
            tag == ReferenceRidTag,
            $"fixed field '{owner}.{name}'",
            requireNull: false);
        CanonicalReferenceContract? contract = CanonicalizeContract(
            source.ReferenceContract,
            tag == ReferenceRidTag,
            $"fixed field '{owner}.{name}'",
            contracts);
        ValidateReplicationPolicy(owner, name, source.Replicated, source.Predict, source.Interpolate, tag);
        return new CanonicalFixedField(
            name,
            rustType,
            memberPath,
            source.Size,
            source.Align,
            tag,
            source.Replicated,
            source.Predict,
            source.Interpolate,
            source.HasInitializer,
            source.DefaultValue.Clone(),
            contract,
            source.FormerNames ?? Array.Empty<string>());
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
        if (source.DefaultValue.ValueKind == JsonValueKind.Undefined)
            throw new WeaverException($"dynamic field '{owner}.{name}' omits defaultValue.");
        IReadOnlyList<string> memberPath = ValidateMemberPath(source.MemberPath, name, owner);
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
        ValidateReferenceDefault(
            source.DefaultValue,
            hasDirectReference,
            $"dynamic field '{owner}.{name}'",
            requireNull: true);
        CanonicalReferenceContract? contract = CanonicalizeContract(
            source.ReferenceContract,
            hasDirectReference,
            $"dynamic field '{owner}.{name}'",
            contracts);
        ValidateReplicationPolicy(owner, name, source.Replicated, source.Predict, source.Interpolate, null);
        return new CanonicalDynamicField(
            name,
            memberPath,
            kind,
            elementTag,
            keyTag,
            valueTag,
            source.Replicated,
            source.Predict,
            source.Interpolate,
            source.HasInitializer,
            source.DefaultValue.Clone(),
            contract,
            elementLayout,
            keyLayout,
            valueLayout,
            source.FormerNames ?? Array.Empty<string>());
    }

    private static CanonicalAggregateField[] CanonicalizeAggregateFields(
        ManifestAggregateField[] source,
        string owner,
        string assemblyIdentity)
    {
        var result = new CanonicalAggregateField[source.Length];
        var names = new HashSet<string>(StringComparer.Ordinal);
        for (int index = 0; index < source.Length; index++)
        {
            ManifestAggregateField field = source[index];
            string name = RequireText(
                field.Name,
                $"aggregate field name in '{owner}'",
                assemblyIdentity);
            if (!names.Add(name))
            {
                throw new WeaverException(
                    $"ECS aggregate field '{name}' is duplicated in {owner}.");
            }
            string typeName = RequireText(
                field.TypeName,
                $"aggregate field '{owner}.{name}' typeName",
                assemblyIdentity);
            IReadOnlyList<string> memberPath = ValidateMemberPath(field.MemberPath, name, owner);
            result[index] = new CanonicalAggregateField(name, memberPath, typeName, field.IsValueType);
        }
        return result;
    }

}
