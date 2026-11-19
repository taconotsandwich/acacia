using System.Text;
using System.Text.Json;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private const int EcsManifestSchemaV1 = 1;

    private static string? ReadManifestJson(ModuleDefinition module, string constName = ManifestConstName)
    {
        TypeDefinition? manifestType = module.GetType(ManifestTypeFullName);
        FieldDefinition? jsonField = manifestType?.Fields
            .FirstOrDefault(f => f.Name == constName && f.IsLiteral);
        return jsonField?.Constant as string;
    }

    /// <summary>
    /// Abstract bases this assembly weaves for scripts deriving from them. They have no
    /// registration or packet layout of their own, so they stay out of the main manifest.
    /// </summary>
    private static List<ManifestType> ReadInheritableBases(ModuleDefinition module)
    {
        string? json = ReadManifestJson(module, InheritableBasesConstName);
        return json is null ? new List<ManifestType>() : ParseManifest(module, json).ScriptTypes;
    }

    private static ParsedManifest ParseManifest(ModuleDefinition module, string json)
    {
        using var document = JsonDocument.Parse(json);
        JsonElement root = document.RootElement;
        RequireExactProperties(
            root,
            "ECS field manifest root",
            "schemaVersion",
            "referenceTypes",
            "types");

        int schemaVersion = root.GetProperty("schemaVersion").GetInt32();
        if (schemaVersion != EcsManifestSchemaV1)
        {
            throw new WeaverException(
                $"ECS field manifest: unsupported version {schemaVersion}; expected {EcsManifestSchemaV1}. " +
                "The source generator and the weaver are out of step.");
        }

        JsonElement typeList = root.GetProperty("types");
        if (typeList.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException("ECS field manifest property 'types' must be an array.");
        }
        JsonElement referenceTypeList = root.GetProperty("referenceTypes");
        if (referenceTypeList.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                "ECS field manifest property 'referenceTypes' must be an array.");
        }
        var types = new List<ManifestType>();
        var referenceTypes = new List<ManifestType>();
        var allTypes = new List<ManifestType>();
        var typeNames = new HashSet<string>(StringComparer.Ordinal);
        var referenceContracts = new Dictionary<string, ManifestReferenceContract>(
            StringComparer.Ordinal);
        var ridSites = new List<string>();
        string? previousReferenceType = null;
        IEnumerable<(JsonElement Element, bool IsReferenceType)> typeElements =
            typeList.EnumerateArray()
                .Select(element => (element, false))
                .Concat(referenceTypeList.EnumerateArray().Select(element => (element, true)));
        foreach ((JsonElement typeElement, bool isReferenceType) in typeElements)
        {
            if (isReferenceType)
            {
                RequireExactProperties(
                    typeElement,
                    "ECS reference type",
                    "fullName",
                    "typeId",
                    "factoryEligible",
                    "fixedFields",
                    "dynamicFields",
                    "aggregateFields");
                JsonElement factoryEligible = typeElement.GetProperty("factoryEligible");
                if (factoryEligible.ValueKind is not JsonValueKind.True)
                {
                    throw new WeaverException(
                        "ECS reference type property 'factoryEligible' must be true.");
                }
            }
            else
            {
                RequireExactProperties(
                    typeElement,
                    "ECS field manifest type",
                    "fullName",
                    "typeId",
                    "fixedFields",
                    "dynamicFields",
                    "aggregateFields");
            }
            string fullName = typeElement.GetProperty("fullName").GetString()
                ?? throw new WeaverException("ECS field manifest type is missing fullName.");
            ValidateTypeFullName(fullName, "ECS field manifest type fullName");
            if (fullName.Length == 0 ||
                typeElement.GetProperty("typeId").ValueKind != JsonValueKind.Number ||
                !typeElement.GetProperty("typeId").TryGetUInt64(out ulong typeId))
            {
                throw new WeaverException(
                    "ECS field manifest type requires nonempty fullName and unsigned 64-bit typeId.");
            }
            if (!typeNames.Add(fullName))
            {
                throw new WeaverException(
                    $"ECS field manifest repeats type '{fullName}'.");
            }
            if (isReferenceType)
            {
                if (previousReferenceType is not null &&
                    string.CompareOrdinal(previousReferenceType, fullName) >= 0)
                {
                    throw new WeaverException(
                        "ECS referenceTypes must be in strict ordinal fullName order.");
                }
                previousReferenceType = fullName;
                ulong expectedTypeId = Acacia.Weaver.XxHash64.Hash(
                    Encoding.UTF8.GetBytes(fullName));
                if (typeId != expectedTypeId)
                {
                    throw new WeaverException(
                        $"ECS reference type '{fullName}' has noncanonical typeId " +
                        $"0x{typeId:X16}; expected xxHash64 0x{expectedTypeId:X16}.");
                }
            }
            var fixedFields = new List<ManifestField>();
            foreach (JsonElement fieldElement in ReadRequiredArray(
                         typeElement, "fixedFields", $"ECS manifest type '{fullName}'").EnumerateArray())
            {
                RequireProperties(
                    fieldElement,
                    $"ECS fixed field in {fullName}",
                    ["formerNames"],
                    "name",
                    "rustType",
                    "memberPath",
                    "size",
                    "align",
                    "typeTag",
                    "replicated",
                    "predict",
                    "interpolate",
                    "hasInitializer",
                    "defaultValue",
                    "referenceContract");
                string name = fieldElement.GetProperty("name").GetString()
                    ?? throw new WeaverException($"ECS fixed field in {fullName} is missing name.");
                string rustType = fieldElement.GetProperty("rustType").GetString()
                    ?? throw new WeaverException(
                        $"ECS fixed field '{fullName}.{name}' is missing rustType.");
                IReadOnlyList<string> memberPath = ReadMemberPath(
                    fieldElement, fullName, "fixed field");
                ValidateManifestMemberName(fullName, "fixed field", name, memberPath);
                byte typeTag = ReadByteProperty(
                    fieldElement, "typeTag", $"ECS fixed field '{fullName}.{name}'");
                if (typeTag > WorldRefTypeTag && typeTag != SerializedReferenceRidTypeTag)
                {
                    throw new WeaverException(
                        $"ECS fixed field '{fullName}.{name}' carries unsupported typeTag {typeTag}; " +
                        $"fixed leaves allow tags 0 through {WorldRefTypeTag} or " +
                        $"RID tag {SerializedReferenceRidTypeTag} only.");
                }
                int size = ReadInt32Property(
                    fieldElement, "size", $"ECS fixed field '{fullName}.{name}'");
                int align = ReadInt32Property(
                    fieldElement, "align", $"ECS fixed field '{fullName}.{name}'");
                bool replicated = fieldElement.GetProperty("replicated").GetBoolean();
                bool predict = fieldElement.GetProperty("predict").GetBoolean();
                bool interpolate = fieldElement.GetProperty("interpolate").GetBoolean();
                ValidateReplicationPolicy(fullName, name, isReferenceType, replicated, predict, interpolate, typeTag);
                ManifestReferenceContract? referenceContract = ParseReferenceContract(
                    fieldElement.GetProperty("referenceContract"),
                    typeTag == SerializedReferenceRidTypeTag,
                    referenceContracts,
                    $"ECS fixed field '{fullName}.{name}'");
                JsonElement defaultValue = fieldElement.GetProperty("defaultValue").Clone();
                ValidateReferenceDefault(
                    defaultValue,
                    typeTag == SerializedReferenceRidTypeTag,
                    $"ECS fixed field '{fullName}.{name}'",
                    requireNull: false);
                if (typeTag == SerializedReferenceRidTypeTag)
                {
                    if (rustType != "u64" || size != 8 || align != 8)
                    {
                        throw new WeaverException(
                            $"ECS fixed RID field '{fullName}.{name}' must use rustType 'u64', " +
                            "size 8, and alignment 8.");
                    }
                    ridSites.Add($"{fullName}.{name}");
                }
                fixedFields.Add(new ManifestField(
                    name,
                    memberPath,
                    size,
                    align,
                    typeTag,
                    replicated,
                    predict,
                    interpolate,
                    fieldElement.GetProperty("hasInitializer").GetBoolean(),
                    defaultValue,
                    referenceContract));
            }

            var dynamicFields = new List<ManifestDynamicField>();
            foreach (JsonElement fieldElement in ReadRequiredArray(
                         typeElement, "dynamicFields", $"ECS manifest type '{fullName}'").EnumerateArray())
            {
                RequireProperties(
                    fieldElement,
                    $"ECS dynamic field in {fullName}",
                    ["formerNames"],
                    "name",
                    "memberPath",
                    "kind",
                    "valueTag",
                    "elementTag",
                    "keyTag",
                    "replicated",
                    "predict",
                    "interpolate",
                    "hasInitializer",
                    "defaultValue",
                    "referenceContract",
                    "elementLayout",
                    "keyLayout",
                    "valueLayout");
                string name = fieldElement.GetProperty("name").GetString()
                    ?? throw new WeaverException($"ECS dynamic field in {fullName} is missing name.");
                bool replicated = fieldElement.GetProperty("replicated").GetBoolean();
                bool predict = fieldElement.GetProperty("predict").GetBoolean();
                bool interpolate = fieldElement.GetProperty("interpolate").GetBoolean();
                ValidateReplicationPolicy(fullName, name, isReferenceType, replicated, predict, interpolate, null);
                IReadOnlyList<string> memberPath = ReadMemberPath(
                    fieldElement, fullName, "dynamic field");
                ValidateManifestMemberName(fullName, "dynamic field", name, memberPath);
                var dynamicField = new ManifestDynamicField(
                    name,
                    memberPath,
                    ReadByteProperty(
                        fieldElement, "kind", $"ECS dynamic field '{fullName}.{name}'"),
                    ReadByteProperty(
                        fieldElement, "valueTag", $"ECS dynamic field '{fullName}.{name}'"),
                    ReadByteProperty(
                        fieldElement, "elementTag", $"ECS dynamic field '{fullName}.{name}'"),
                    ReadByteProperty(
                        fieldElement, "keyTag", $"ECS dynamic field '{fullName}.{name}'"),
                    replicated,
                    predict,
                    interpolate,
                    fieldElement.GetProperty("hasInitializer").GetBoolean(),
                    fieldElement.GetProperty("defaultValue").Clone(),
                    ReadAggregateLayout(
                        fieldElement,
                        "elementLayout",
                        fullName,
                        name,
                        referenceContracts,
                        ridSites),
                    ReadAggregateLayout(
                        fieldElement,
                        "keyLayout",
                        fullName,
                        name,
                        referenceContracts,
                        ridSites),
                    ReadAggregateLayout(
                        fieldElement,
                        "valueLayout",
                        fullName,
                        name,
                        referenceContracts,
                        ridSites),
                    ReferenceContract: null);
                ValidateDynamicLayoutShape(fullName, dynamicField);
                bool directReferenceRole = HasDirectReferenceRole(dynamicField);
                dynamicField = dynamicField with
                {
                    ReferenceContract = ParseReferenceContract(
                        fieldElement.GetProperty("referenceContract"),
                        directReferenceRole,
                        referenceContracts,
                        $"ECS dynamic field '{fullName}.{name}'"),
                };
                if (directReferenceRole)
                {
                    ValidateReferenceDefault(
                        dynamicField.DefaultValue,
                        isReference: true,
                        $"ECS dynamic field '{fullName}.{name}'",
                        requireNull: true);
                    ridSites.Add($"{fullName}.{name}");
                }
                dynamicFields.Add(dynamicField);
            }

            var aggregateFields = new List<ManifestAggregateField>();
            var aggregateNames = new HashSet<string>(StringComparer.Ordinal);
            foreach (JsonElement aggregateElement in
                     ReadRequiredArray(
                         typeElement,
                         "aggregateFields",
                         $"ECS manifest type '{fullName}'").EnumerateArray())
            {
                RequireExactProperties(
                    aggregateElement,
                    $"ECS aggregate field in {fullName}",
                    "name",
                    "memberPath",
                    "typeName",
                    "isValueType");
                string name = aggregateElement.GetProperty("name").GetString()
                    ?? throw new WeaverException(
                        $"ECS aggregate field in {fullName} is missing name.");
                IReadOnlyList<string> memberPath = ReadMemberPath(
                    aggregateElement, fullName, "aggregate field");
                ValidateManifestMemberName(fullName, "aggregate field", name, memberPath);
                if (!aggregateNames.Add(name))
                {
                    throw new WeaverException(
                        $"ECS aggregate field '{name}' is duplicated in {fullName}.");
                }
                string typeName = aggregateElement.GetProperty("typeName").GetString()
                    ?? throw new WeaverException(
                        $"ECS aggregate field in {fullName} is missing typeName.");
                if (typeName.Length == 0)
                {
                    throw new WeaverException(
                        $"ECS aggregate field '{name}' in {fullName} has empty typeName.");
                }
                aggregateFields.Add(new ManifestAggregateField(
                    name,
                    memberPath,
                    typeName,
                    aggregateElement.GetProperty("isValueType").GetBoolean()));
            }

            ValidateStoredPaths(fullName, fixedFields, dynamicFields);
            ValidateAggregatePaths(fullName, aggregateFields);
            var manifestType = new ManifestType(
                fullName,
                typeId,
                fixedFields,
                dynamicFields,
                aggregateFields);
            allTypes.Add(manifestType);
            if (isReferenceType)
            {
                referenceTypes.Add(manifestType);
            }
            else
            {
                types.Add(manifestType);
            }
        }

        ValidateTypeIds(allTypes);
        ValidateReferenceTypeUnion(referenceTypes, referenceContracts.Values);
        ValidateReferenceContractsAgainstIl(module, referenceTypes, referenceContracts.Values);

        return new ParsedManifest(types, referenceTypes);
    }

}
