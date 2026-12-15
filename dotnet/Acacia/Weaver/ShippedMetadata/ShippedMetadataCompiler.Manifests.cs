using System.Text;
using System.Text.Json;
using Acacia.Shared;

namespace Acacia.Weaver.ShippedMetadata;

public static partial class ShippedMetadataCompiler
{
    internal const int ManifestSchema = 0;

    private static (string Behavior, string Data, string Descriptor) MergeJsonManifests(
        IReadOnlyList<ShippedAssemblyMetadata> assemblies)
    {
        foreach (ShippedAssemblyMetadata assembly in assemblies)
            ValidatePairedScriptManifests(assembly);
        string behavior = MergeManifestRows(
            assemblies.Select(assembly => (
                assembly.AssemblyIdentity,
                assembly.BehaviorManifestJson)),
            ManifestSchema,
            "behaviors",
            "behavior",
            "fullName",
            "typeId");
        string data = MergeManifestRows(
            assemblies.Select(assembly => (
                assembly.AssemblyIdentity,
                assembly.DataManifestJson)),
            ManifestSchema,
            "types",
            "data type",
            "fullName",
            "typeId");
        string descriptor = MergeManifestRows(
            assemblies.Select(assembly => (
                assembly.AssemblyIdentity,
                assembly.DescriptorManifestJson)),
            ManifestSchema,
            "components",
            "descriptor",
            "id",
            "key");
        return (behavior, data, descriptor);
    }

    private static void ValidatePairedScriptManifests(ShippedAssemblyMetadata assembly)
    {
        Dictionary<string, CanonicalTypeMetadata> expected = assembly.Canonical.ScriptTypes
            .ToDictionary(type => type.FullName, StringComparer.Ordinal);
        var descriptorDimensions = new Dictionary<string, string>(StringComparer.Ordinal);
        using (JsonDocument behavior = ParseManifest(
                   assembly.BehaviorManifestJson,
                   assembly.AssemblyIdentity,
                   "behavior"))
        {
            JsonElement root = behavior.RootElement;
            ValidateUniqueProperties(root, assembly.AssemblyIdentity, "behavior", "$root");
            RequireExactProperties(root, ["schemaVersion", "behaviors"], "behavior manifest root");
            if (!root.TryGetProperty("schemaVersion", out JsonElement schema) ||
                !schema.TryGetInt32(out int version) || version != ManifestSchema ||
                !root.TryGetProperty("behaviors", out JsonElement rows) ||
                rows.ValueKind != JsonValueKind.Array)
            {
                throw new WeaverException(
                    $"assembly '{assembly.AssemblyIdentity}' has an invalid behavior manifest.");
            }
            var actual = new Dictionary<string, ulong>(StringComparer.Ordinal);
            foreach (JsonElement row in rows.EnumerateArray())
            {
                if (row.ValueKind != JsonValueKind.Object)
                    throw new WeaverException("behavior manifest contains a non-object row.");
                RequireProperties(
                    row,
                    ["fullName", "name", "typeId", "callbackMask", "dimension"],
                    ["formerNames"],
                    "behavior manifest row");
                string fullName = RequireManifestKey(
                    row,
                    "fullName",
                    assembly.AssemblyIdentity,
                    "behavior");
                ValidateFormerNames(row, fullName);
                string typeIdText = RequireManifestKey(
                    row,
                    "typeId",
                    assembly.AssemblyIdentity,
                    "behavior");
                ulong typeId = ulong.Parse(
                    typeIdText,
                    System.Globalization.CultureInfo.InvariantCulture);
                string name = RequireManifestKey(
                    row,
                    "name",
                    assembly.AssemblyIdentity,
                    "behavior");
                if (!string.Equals(name, SimpleName(fullName), StringComparison.Ordinal) ||
                    !row.TryGetProperty("callbackMask", out JsonElement callbackMask) ||
                    !callbackMask.TryGetUInt16(out _) ||
                    !row.TryGetProperty("dimension", out JsonElement dimensionElement) ||
                    dimensionElement.ValueKind != JsonValueKind.String ||
                    dimensionElement.GetString() is not ("general" or "2d" or "3d"))
                {
                    throw new WeaverException(
                        $"behavior manifest row '{fullName}' has invalid name, callbackMask, or dimension.");
                }
                if (!actual.TryAdd(fullName, typeId))
                    throw new WeaverException($"behavior manifest repeats '{fullName}'.");
                descriptorDimensions.Add(fullName,
                    Acacia.Shared.ScriptDimensionContract.DescriptorDimension(dimensionElement.GetString()!));
            }
            if (actual.Count != expected.Count || expected.Any(pair =>
                    !actual.TryGetValue(pair.Key, out ulong typeId) ||
                    typeId != pair.Value.TypeId))
            {
                throw new WeaverException(
                    $"assembly '{assembly.AssemblyIdentity}' behavior rows do not exactly match " +
                    "its canonical script field-map owners.");
            }
        }

        ValidateDataManifest(assembly);

        using JsonDocument descriptor = ParseManifest(
            assembly.DescriptorManifestJson,
            assembly.AssemblyIdentity,
            "descriptor");
        JsonElement descriptorRoot = descriptor.RootElement;
        ValidateUniqueProperties(
            descriptorRoot,
            assembly.AssemblyIdentity,
            "descriptor",
            "$root");
        RequireExactProperties(
            descriptorRoot,
            ["schemaVersion", "components"],
            "descriptor manifest root");
        if (!descriptorRoot.TryGetProperty("schemaVersion", out JsonElement descriptorSchema) ||
            !descriptorSchema.TryGetInt32(out int descriptorVersion) ||
            descriptorVersion != ManifestSchema ||
            !descriptorRoot.TryGetProperty("components", out JsonElement components) ||
            components.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"assembly '{assembly.AssemblyIdentity}' has an invalid descriptor manifest.");
        }
        const string scriptKeyPrefix = "script://GameAssembly/";
        var descriptorOwners = new HashSet<string>(StringComparer.Ordinal);
        foreach (JsonElement component in components.EnumerateArray())
        {
            if (component.ValueKind != JsonValueKind.Object)
                throw new WeaverException("descriptor manifest contains a non-object component.");
            RequireProperties(
                component,
                [
                    "id", "key", "name", "displayName", "category", "classification",
                    "dimension", "required", "fields",
                ],
                ["menuOrder", "helpUrl", "icon", "selectionBase"],
                "descriptor component");
            string key = RequireManifestKey(
                component,
                "key",
                assembly.AssemblyIdentity,
                "descriptor");
            if (!key.StartsWith(scriptKeyPrefix, StringComparison.Ordinal))
                throw new WeaverException($"descriptor component key '{key}' is not a script owner.");
            string ownerName = key[scriptKeyPrefix.Length..];
            if (!expected.TryGetValue(ownerName, out CanonicalTypeMetadata? owner) ||
                !descriptorOwners.Add(ownerName))
            {
                throw new WeaverException(
                    $"assembly '{assembly.AssemblyIdentity}' descriptor claims unknown or duplicate " +
                    $"script owner '{ownerName}'.");
            }
            string id = RequireManifestKey(
                component,
                "id",
                assembly.AssemblyIdentity,
                "descriptor");
            string name = RequireManifestKey(
                component,
                "name",
                assembly.AssemblyIdentity,
                "descriptor");
            // An [AddComponentMenu] name may differ from the type's; it only
            // has to be present.
            RequireManifestKey(
                component,
                "displayName",
                assembly.AssemblyIdentity,
                "descriptor");
            if (!string.Equals(id, DescriptorIdContract.DescriptorId(key), StringComparison.Ordinal) ||
                !string.Equals(name, SimpleName(ownerName), StringComparison.Ordinal))
            {
                throw new WeaverException(
                    $"descriptor script owner '{ownerName}' has noncanonical identity metadata.");
            }
            ValidateDescriptorPlacement(component, ownerName);
            ValidateDescriptorHelpAndIcon(component, ownerName);
            ValidateDescriptorSelectionBase(component, ownerName);
            ValidateDescriptorClassification(component, ownerName);
            JsonElement dimension = component.GetProperty("dimension");
            if (dimension.ValueKind != JsonValueKind.String ||
                dimension.GetString() != descriptorDimensions[ownerName])
            {
                throw new WeaverException(
                    $"descriptor script owner '{ownerName}' has a dimension inconsistent with its behavior manifest.");
            }
            ValidateDescriptorRequirements(component, ownerName);
            if (!component.TryGetProperty("fields", out JsonElement fields) ||
                fields.ValueKind != JsonValueKind.Array)
            {
                throw new WeaverException(
                    $"descriptor script owner '{ownerName}' omits its fields array.");
            }
            var actualFields = new HashSet<string>(StringComparer.Ordinal);
            foreach (JsonElement field in fields.EnumerateArray())
            {
                if (field.ValueKind != JsonValueKind.Object)
                    throw new WeaverException($"descriptor script owner '{ownerName}' has a non-object field.");
                ValidateDescriptorFieldShape(field, ownerName);
                string fieldName = RequireManifestKey(
                    field,
                    "name",
                    assembly.AssemblyIdentity,
                    "descriptor field");
                if (!actualFields.Add(fieldName))
                    throw new WeaverException(
                        $"descriptor script owner '{ownerName}' repeats field '{fieldName}'.");
            }
            HashSet<string> expectedFields = owner.FixedFields
                .Select(field => FieldRoot(field.Name))
                .Concat(owner.DynamicFields.Select(field => FieldRoot(field.Name)))
                .ToHashSet(StringComparer.Ordinal);
            if (!actualFields.SetEquals(expectedFields))
            {
                throw new WeaverException(
                    $"descriptor fields for script owner '{ownerName}' do not exactly match its " +
                    "authoritative field-map roots.");
            }
        }
        if (descriptorOwners.Count != expected.Count)
        {
            throw new WeaverException(
                $"assembly '{assembly.AssemblyIdentity}' descriptor rows do not exactly match its " +
                "canonical script field-map owners.");
        }
    }

    private static void ValidateDataManifest(ShippedAssemblyMetadata assembly)
    {
        using JsonDocument document = ParseManifest(
            assembly.DataManifestJson,
            assembly.AssemblyIdentity,
            "data type");
        JsonElement root = document.RootElement;
        ValidateUniqueProperties(root, assembly.AssemblyIdentity, "data type", "$root");
        RequireExactProperties(root, ["schemaVersion", "types"], "data manifest root");
        if (!root.TryGetProperty("schemaVersion", out JsonElement schema) ||
            !schema.TryGetInt32(out int version) || version != ManifestSchema ||
            !root.TryGetProperty("types", out JsonElement types) ||
            types.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"assembly '{assembly.AssemblyIdentity}' has an invalid data manifest.");
        }
        var names = new HashSet<string>(StringComparer.Ordinal);
        var ids = new HashSet<ulong>();
        foreach (JsonElement type in types.EnumerateArray())
        {
            if (type.ValueKind != JsonValueKind.Object)
                throw new WeaverException("data manifest contains a non-object type.");
            RequireExactProperties(type, ["fullName", "name", "typeId", "fields"], "data type row");
            string fullName = RequireManifestKey(
                type,
                "fullName",
                assembly.AssemblyIdentity,
                "data type");
            string name = RequireManifestKey(
                type,
                "name",
                assembly.AssemblyIdentity,
                "data type");
            ulong typeId = ulong.Parse(
                RequireManifestKey(type, "typeId", assembly.AssemblyIdentity, "data type"),
                System.Globalization.CultureInfo.InvariantCulture);
            ulong expectedTypeId = XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));
            if (!names.Add(fullName) || !ids.Add(typeId) || typeId != expectedTypeId ||
                !string.Equals(name, SimpleName(fullName), StringComparison.Ordinal))
            {
                throw new WeaverException($"data type '{fullName}' has noncanonical or duplicate identity.");
            }
            if (!type.TryGetProperty("fields", out JsonElement fields) ||
                fields.ValueKind != JsonValueKind.Array)
            {
                throw new WeaverException($"data type '{fullName}' omits fields.");
            }
            var fieldNames = new HashSet<string>(StringComparer.Ordinal);
            foreach (JsonElement field in fields.EnumerateArray())
            {
                if (field.ValueKind != JsonValueKind.Object)
                    throw new WeaverException($"data type '{fullName}' has a non-object field.");
                RequireExactProperties(field, ["name", "tomlKey", "type"], "data field");
                string fieldName = RequireManifestKey(
                    field,
                    "name",
                    assembly.AssemblyIdentity,
                    "data field");
                string tomlKey = RequireManifestKey(
                    field,
                    "tomlKey",
                    assembly.AssemblyIdentity,
                    "data field");
                if (!fieldNames.Add(fieldName) ||
                    !string.Equals(fieldName, tomlKey, StringComparison.Ordinal) ||
                    !field.TryGetProperty("type", out JsonElement fieldType) ||
                    fieldType.ValueKind is not (JsonValueKind.String or JsonValueKind.Object))
                {
                    throw new WeaverException($"data type '{fullName}' has invalid field '{fieldName}'.");
                }
            }
        }
    }

}
