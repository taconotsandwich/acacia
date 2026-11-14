using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Weaver;

internal static partial class ShippedMetadataCanonicalizer
{
    private const int EcsManifestSchemaV1 = 1;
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
        ValidateMemberPath(source.MemberPath, name, owner);
        CanonicalReferenceContract? contract = CanonicalizeContract(
            source.ReferenceContract,
            tag == ReferenceRidTag,
            $"fixed field '{owner}.{name}'",
            contracts);
        ValidateReplicationPolicy(owner, name, source.Replicated, source.Predict, source.Interpolate, tag);
        return new CanonicalFixedField(
            name,
            rustType,
            source.Size,
            source.Align,
            tag,
            source.Replicated,
            source.Predict,
            source.Interpolate,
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
        ValidateReplicationPolicy(owner, name, source.Replicated, source.Predict, source.Interpolate, null);
        return new CanonicalDynamicField(
            name,
            kind,
            elementTag,
            keyTag,
            valueTag,
            source.Replicated,
            source.Predict,
            source.Interpolate,
            source.DefaultValue.Clone(),
            contract,
            elementLayout,
            keyLayout,
            valueLayout,
            source.FormerNames ?? Array.Empty<string>());
    }

}
