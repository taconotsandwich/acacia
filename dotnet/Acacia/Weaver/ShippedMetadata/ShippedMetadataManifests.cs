using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace Acacia.Weaver;

public static partial class ShippedMetadataCompiler
{
    private static (string Behavior, string Data, string Descriptor) MergeJsonManifests(
        IReadOnlyList<ShippedAssemblyMetadata> assemblies)
    {
        foreach (ShippedAssemblyMetadata assembly in assemblies)
            ValidatePairedScriptManifests(assembly);
        string behavior = MergeManifestRows(
            assemblies.Select(assembly => (
                assembly.AssemblyIdentity,
                assembly.BehaviorManifestJson)),
            1,
            "behaviors",
            "behavior",
            "fullName",
            "typeId");
        string data = MergeManifestRows(
            assemblies.Select(assembly => (
                assembly.AssemblyIdentity,
                assembly.DataManifestJson)),
            1,
            "types",
            "data type",
            "fullName",
            "typeId");
        string descriptor = MergeManifestRows(
            assemblies.Select(assembly => (
                assembly.AssemblyIdentity,
                assembly.DescriptorManifestJson)),
            2,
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
        using (JsonDocument behavior = ParseManifest(
                   assembly.BehaviorManifestJson,
                   assembly.AssemblyIdentity,
                   "behavior"))
        {
            JsonElement root = behavior.RootElement;
            ValidateUniqueProperties(root, assembly.AssemblyIdentity, "behavior", "$root");
            RequireExactProperties(root, ["schemaVersion", "behaviors"], "behavior manifest root");
            if (!root.TryGetProperty("schemaVersion", out JsonElement schema) ||
                !schema.TryGetInt32(out int version) || version != 1 ||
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
                RequireExactProperties(
                    row,
                    ["fullName", "name", "typeId", "callbackMask", "dimension"],
                    "behavior manifest row");
                string fullName = RequireManifestKey(
                    row,
                    "fullName",
                    assembly.AssemblyIdentity,
                    "behavior");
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
                    !callbackMask.TryGetByte(out _) ||
                    !row.TryGetProperty("dimension", out JsonElement dimensionElement) ||
                    dimensionElement.ValueKind != JsonValueKind.String ||
                    dimensionElement.GetString() is not ("general" or "2d" or "3d"))
                {
                    throw new WeaverException(
                        $"behavior manifest row '{fullName}' has invalid name, callbackMask, or dimension.");
                }
                if (!actual.TryAdd(fullName, typeId))
                    throw new WeaverException($"behavior manifest repeats '{fullName}'.");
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
            !descriptorSchema.TryGetInt32(out int descriptorVersion) || descriptorVersion != 2 ||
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
            RequireExactProperties(
                component,
                [
                    "id", "key", "name", "displayName", "category", "classification",
                    "required", "fields",
                ],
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
            string displayName = RequireManifestKey(
                component,
                "displayName",
                assembly.AssemblyIdentity,
                "descriptor");
            string category = RequireManifestKey(
                component,
                "category",
                assembly.AssemblyIdentity,
                "descriptor");
            if (!string.Equals(id, DescriptorIdForKey(key), StringComparison.Ordinal) ||
                !string.Equals(name, SimpleName(ownerName), StringComparison.Ordinal) ||
                !string.Equals(displayName, name, StringComparison.Ordinal) ||
                !string.Equals(category, "scripting", StringComparison.Ordinal))
            {
                throw new WeaverException(
                    $"descriptor script owner '{ownerName}' has noncanonical identity metadata.");
            }
            ValidateDescriptorClassification(component, ownerName);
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
            !schema.TryGetInt32(out int version) || version != 1 ||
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

    private static void ValidateDescriptorClassification(JsonElement component, string ownerName)
    {
        if (!component.TryGetProperty("classification", out JsonElement classification) ||
            classification.ValueKind != JsonValueKind.Object)
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' omits classification.");
        }
        RequireExactProperties(
            classification,
            ["authoring", "runtimeOnly", "hidden", "serializable", "scriptVisible"],
            "descriptor classification");
        if (!HasBooleanValue(classification, "authoring", true) ||
            !HasBooleanValue(classification, "runtimeOnly", false) ||
            !HasBooleanValue(classification, "hidden", false) ||
            !HasBooleanValue(classification, "serializable", true) ||
            !HasBooleanValue(classification, "scriptVisible", true))
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has invalid classification.");
        }
    }

    private static void ValidateDescriptorRequirements(JsonElement component, string ownerName)
    {
        if (!component.TryGetProperty("required", out JsonElement required) ||
            required.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' omits required refs.");
        }
        var keys = new HashSet<string>(StringComparer.Ordinal);
        foreach (JsonElement reference in required.EnumerateArray())
        {
            if (reference.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"descriptor script owner '{ownerName}' has invalid required ref.");
            RequireExactProperties(reference, ["id", "key"], "descriptor required ref");
            JsonElement keyElement = reference.GetProperty("key");
            JsonElement idElement = reference.GetProperty("id");
            string key = keyElement.ValueKind == JsonValueKind.String
                ? keyElement.GetString() ?? string.Empty
                : string.Empty;
            string id = idElement.ValueKind == JsonValueKind.String
                ? idElement.GetString() ?? string.Empty
                : string.Empty;
            if (key.Length == 0 || !keys.Add(key) ||
                !string.Equals(id, DescriptorIdForKey(key), StringComparison.Ordinal))
            {
                throw new WeaverException($"descriptor script owner '{ownerName}' has noncanonical required ref.");
            }
        }
    }

    private static void ValidateDescriptorFieldShape(JsonElement field, string ownerName)
    {
        string[] required = ["name", "displayName", "ty", "attributes", "visibility"];
        string[] names = field.EnumerateObject().Select(property => property.Name).ToArray();
        if (names.Except(required.Append("defaultValue"), StringComparer.Ordinal).Any() ||
            required.Any(name => !field.TryGetProperty(name, out _)))
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed field schema.");
        }
        if (field.GetProperty("displayName").ValueKind != JsonValueKind.String ||
            field.GetProperty("ty").ValueKind != JsonValueKind.Object ||
            field.GetProperty("attributes").ValueKind != JsonValueKind.Array ||
            field.GetProperty("visibility").ValueKind != JsonValueKind.Object)
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed field values.");
        }
        if (string.IsNullOrWhiteSpace(field.GetProperty("displayName").GetString()))
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has an empty field display name.");
        }
        ValidateDescriptorFieldType(field.GetProperty("ty"), ownerName);
        ValidateDescriptorAttributes(field.GetProperty("attributes"), ownerName);
        JsonElement visibility = field.GetProperty("visibility");
        RequireExactProperties(
            visibility,
            ["serializable", "editorVisible", "scriptVisible"],
            "descriptor field visibility");
        if (!HasBooleanValue(visibility, "serializable", true) ||
            !HasBooleanValue(visibility, "scriptVisible", true) ||
            visibility.GetProperty("editorVisible").ValueKind is not
                (JsonValueKind.True or JsonValueKind.False))
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has invalid field visibility.");
        }
    }

    private static void ValidateDescriptorFieldType(JsonElement type, string ownerName)
    {
        if (type.ValueKind != JsonValueKind.Object ||
            !type.TryGetProperty("kind", out JsonElement kindElement) ||
            kindElement.ValueKind != JsonValueKind.String ||
            string.IsNullOrWhiteSpace(kindElement.GetString()))
        {
            throw new WeaverException(
                $"descriptor script owner '{ownerName}' has a malformed field type.");
        }

        string kind = kindElement.GetString()!;
        switch (kind)
        {
            case "f32":
            case "f64":
            case "i32":
            case "i64":
            case "u32":
            case "u64":
            case "bool":
            case "string":
            case "vec2":
            case "vec3":
            case "vec4":
            case "quat":
            case "color":
            case "entityRef":
                RequireExactProperties(type, ["kind"], "descriptor field type");
                return;
            case "enum":
                RequireExactProperties(type, ["kind", "variants"], "descriptor enum field type");
                if (type.GetProperty("variants").ValueKind != JsonValueKind.Array ||
                    type.GetProperty("variants").EnumerateArray().Any(variant =>
                        variant.ValueKind != JsonValueKind.String ||
                        string.IsNullOrWhiteSpace(variant.GetString())))
                {
                    throw new WeaverException(
                        $"descriptor script owner '{ownerName}' has malformed enum variants.");
                }
                return;
            case "array":
                RequireExactProperties(type, ["kind", "element"], "descriptor array field type");
                ValidateDescriptorFieldType(type.GetProperty("element"), ownerName);
                return;
            case "table":
                RequireExactProperties(type, ["kind", "fields"], "descriptor table field type");
                ValidateDescriptorNestedFields(type.GetProperty("fields"), ownerName);
                return;
            case "assetRef":
                RequireExactProperties(type, ["kind", "asset_type"], "descriptor asset-ref field type");
                ValidateDescriptorRef(type.GetProperty("asset_type"), ownerName, allowNull: true);
                return;
            case "componentRef":
                RequireExactProperties(
                    type,
                    ["kind", "component_type"],
                    "descriptor component-ref field type");
                ValidateDescriptorRef(type.GetProperty("component_type"), ownerName, allowNull: false);
                return;
            case "reference":
                RequireExactProperties(type, ["kind", "contract"], "descriptor reference field type");
                ValidateDescriptorReferenceContract(type.GetProperty("contract"), ownerName);
                return;
            default:
                throw new WeaverException(
                    $"descriptor script owner '{ownerName}' uses unknown field type '{kind}'.");
        }
    }

    private static void ValidateDescriptorNestedFields(JsonElement fields, string ownerName)
    {
        if (fields.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"descriptor script owner '{ownerName}' has malformed nested fields.");
        }
        var names = new HashSet<string>(StringComparer.Ordinal);
        foreach (JsonElement field in fields.EnumerateArray())
        {
            if (field.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"descriptor script owner '{ownerName}' has a non-object nested field.");
            string[] required = ["name", "displayName", "ty", "visibility"];
            string[] allowed = [.. required, "attributes", "defaultValue"];
            string[] actual = field.EnumerateObject().Select(property => property.Name).ToArray();
            if (actual.Except(allowed, StringComparer.Ordinal).Any() ||
                required.Any(name => !field.TryGetProperty(name, out _)))
            {
                throw new WeaverException(
                    $"descriptor script owner '{ownerName}' has malformed nested field schema.");
            }
            JsonElement nameElement = field.GetProperty("name");
            JsonElement displayName = field.GetProperty("displayName");
            string name = nameElement.ValueKind == JsonValueKind.String
                ? nameElement.GetString() ?? string.Empty
                : string.Empty;
            if (string.IsNullOrWhiteSpace(name) || !names.Add(name) ||
                displayName.ValueKind != JsonValueKind.String ||
                string.IsNullOrWhiteSpace(displayName.GetString()))
            {
                throw new WeaverException(
                    $"descriptor script owner '{ownerName}' has invalid nested field identity.");
            }
            ValidateDescriptorFieldType(field.GetProperty("ty"), ownerName);
            if (field.TryGetProperty("attributes", out JsonElement attributes))
                ValidateDescriptorAttributes(attributes, ownerName);
            ValidateDescriptorVisibility(field.GetProperty("visibility"), ownerName);
        }
    }

    private static void ValidateDescriptorAttributes(JsonElement attributes, string ownerName)
    {
        if (attributes.ValueKind != JsonValueKind.Array)
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed attributes.");
        foreach (JsonElement attribute in attributes.EnumerateArray())
        {
            if (attribute.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"descriptor script owner '{ownerName}' has a non-object attribute.");
            RequireExactProperties(attribute, ["name", "arguments"], "descriptor field attribute");
            JsonElement name = attribute.GetProperty("name");
            JsonElement arguments = attribute.GetProperty("arguments");
            if (name.ValueKind != JsonValueKind.String ||
                string.IsNullOrWhiteSpace(name.GetString()) ||
                arguments.ValueKind is not (JsonValueKind.Null or JsonValueKind.Object))
            {
                throw new WeaverException(
                    $"descriptor script owner '{ownerName}' has a malformed field attribute.");
            }
        }
    }

    private static void ValidateDescriptorVisibility(JsonElement visibility, string ownerName)
    {
        if (visibility.ValueKind != JsonValueKind.Object)
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed visibility.");
        RequireExactProperties(
            visibility,
            ["serializable", "editorVisible", "scriptVisible"],
            "descriptor field visibility");
        if (!HasBooleanValue(visibility, "serializable", true) ||
            !HasBooleanValue(visibility, "scriptVisible", true) ||
            visibility.GetProperty("editorVisible").ValueKind is not
                (JsonValueKind.True or JsonValueKind.False))
        {
            throw new WeaverException(
                $"descriptor script owner '{ownerName}' has invalid field visibility.");
        }
    }

    private static void ValidateDescriptorRef(
        JsonElement reference,
        string ownerName,
        bool allowNull)
    {
        if (allowNull && reference.ValueKind == JsonValueKind.Null)
            return;
        if (reference.ValueKind != JsonValueKind.Object)
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed descriptor ref.");
        RequireExactProperties(reference, ["id", "key"], "descriptor field reference");
        JsonElement idElement = reference.GetProperty("id");
        JsonElement keyElement = reference.GetProperty("key");
        string id = idElement.ValueKind == JsonValueKind.String
            ? idElement.GetString() ?? string.Empty
            : string.Empty;
        string key = keyElement.ValueKind == JsonValueKind.String
            ? keyElement.GetString() ?? string.Empty
            : string.Empty;
        if (string.IsNullOrWhiteSpace(key) ||
            !string.Equals(id, DescriptorIdForKey(key), StringComparison.Ordinal))
        {
            throw new WeaverException(
                $"descriptor script owner '{ownerName}' has noncanonical descriptor ref.");
        }
    }

    private static void ValidateDescriptorReferenceContract(
        JsonElement contract,
        string ownerName)
    {
        if (contract.ValueKind != JsonValueKind.Object)
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed reference contract.");
        RequireExactProperties(
            contract,
            ["declared_type", "implementers"],
            "descriptor reference contract");
        JsonElement declaredType = contract.GetProperty("declared_type");
        JsonElement implementers = contract.GetProperty("implementers");
        if (declaredType.ValueKind != JsonValueKind.String ||
            string.IsNullOrWhiteSpace(declaredType.GetString()) ||
            implementers.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed reference contract.");
        }
        var names = new HashSet<string>(StringComparer.Ordinal);
        var ids = new HashSet<ulong>();
        foreach (JsonElement implementer in implementers.EnumerateArray())
        {
            if (implementer.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"descriptor script owner '{ownerName}' has invalid implementer.");
            RequireExactProperties(
                implementer,
                ["full_name", "type_id"],
                "descriptor reference implementer");
            JsonElement fullNameElement = implementer.GetProperty("full_name");
            JsonElement typeIdElement = implementer.GetProperty("type_id");
            string fullName = fullNameElement.ValueKind == JsonValueKind.String
                ? fullNameElement.GetString() ?? string.Empty
                : string.Empty;
            if (string.IsNullOrWhiteSpace(fullName) ||
                !typeIdElement.TryGetUInt64(out ulong typeId) || typeId == 0 ||
                typeId != XxHash64.Hash(Encoding.UTF8.GetBytes(fullName)) ||
                !names.Add(fullName) || !ids.Add(typeId))
            {
                throw new WeaverException(
                    $"descriptor script owner '{ownerName}' has noncanonical reference implementer.");
            }
        }
    }

    private static bool HasBooleanValue(JsonElement value, string property, bool expected)
    {
        JsonElement element = value.GetProperty(property);
        return element.ValueKind is JsonValueKind.True or JsonValueKind.False &&
            element.GetBoolean() == expected;
    }

    private static void RequireExactProperties(
        JsonElement value,
        IReadOnlyCollection<string> expected,
        string context)
    {
        if (value.ValueKind != JsonValueKind.Object)
            throw new WeaverException($"{context} must be an object.");
        string[] actual = value.EnumerateObject().Select(property => property.Name).ToArray();
        if (actual.Length != expected.Count ||
            actual.Except(expected, StringComparer.Ordinal).Any())
        {
            throw new WeaverException($"{context} has missing or unknown properties.");
        }
    }

    internal static string DescriptorIdForKey(string key)
    {
        byte[] descriptorNamespace =
        [
            0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1,
            0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8,
        ];
        byte[] name = Encoding.UTF8.GetBytes("acacia://descriptor/" + key);
        byte[] input = new byte[descriptorNamespace.Length + name.Length];
        descriptorNamespace.CopyTo(input, 0);
        name.CopyTo(input, descriptorNamespace.Length);
        byte[] hash = SHA1.HashData(input);
        hash[6] = (byte)((hash[6] & 0x0f) | 0x50);
        hash[8] = (byte)((hash[8] & 0x3f) | 0x80);
        return string.Create(36, hash, static (span, bytes) =>
        {
            const string hex = "0123456789abcdef";
            int output = 0;
            for (int index = 0; index < 16; index++)
            {
                if (index is 4 or 6 or 8 or 10)
                    span[output++] = '-';
                span[output++] = hex[bytes[index] >> 4];
                span[output++] = hex[bytes[index] & 0x0f];
            }
        });
    }

    private static string FieldRoot(string name)
    {
        int separator = name.IndexOf('.');
        return separator < 0 ? name : name[..separator];
    }

    private static string MergeManifestRows(
        IEnumerable<(string AssemblyIdentity, string Json)> sources,
        int expectedSchema,
        string arrayName,
        string rowKind,
        string primaryKey,
        string secondaryKey)
    {
        var rows = new List<ManifestRow>();
        var primaryOwners = new Dictionary<string, string>(StringComparer.Ordinal);
        var secondaryOwners = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach ((string assemblyIdentity, string json) in sources)
        {
            using JsonDocument document = ParseManifest(json, assemblyIdentity, rowKind);
            JsonElement root = document.RootElement;
            ValidateUniqueProperties(root, assemblyIdentity, rowKind, "$root");
            if (root.ValueKind != JsonValueKind.Object ||
                !root.TryGetProperty("schemaVersion", out JsonElement schema) ||
                !schema.TryGetInt32(out int actualSchema) ||
                actualSchema != expectedSchema ||
                !root.TryGetProperty(arrayName, out JsonElement values) ||
                values.ValueKind != JsonValueKind.Array)
            {
                throw new WeaverException(
                    $"assembly '{assemblyIdentity}' has an invalid {rowKind} manifest; expected " +
                    $"schema {expectedSchema} with an '{arrayName}' array.");
            }
            foreach (JsonElement value in values.EnumerateArray())
            {
                if (value.ValueKind != JsonValueKind.Object)
                {
                    throw new WeaverException(
                        $"assembly '{assemblyIdentity}' has a non-object {rowKind} manifest row.");
                }
                string primary = RequireManifestKey(
                    value,
                    primaryKey,
                    assemblyIdentity,
                    rowKind);
                string secondary = RequireManifestKey(
                    value,
                    secondaryKey,
                    assemblyIdentity,
                    rowKind);
                RegisterManifestKey(primaryOwners, primary, assemblyIdentity, rowKind, primaryKey);
                RegisterManifestKey(
                    secondaryOwners,
                    secondary,
                    assemblyIdentity,
                    rowKind,
                    secondaryKey);
                rows.Add(new ManifestRow(primary, secondary, value.Clone()));
            }
        }

        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartObject();
            writer.WriteNumber("schemaVersion", expectedSchema);
            writer.WritePropertyName(arrayName);
            writer.WriteStartArray();
            foreach (ManifestRow row in rows
                         .OrderBy(row => row.Primary, StringComparer.Ordinal)
                         .ThenBy(row => row.Secondary, StringComparer.Ordinal))
            {
                WriteCanonicalJson(writer, row.Value);
            }
            writer.WriteEndArray();
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(stream.ToArray()) + "\n";
    }

    private static JsonDocument ParseManifest(
        string json,
        string assemblyIdentity,
        string rowKind)
    {
        try
        {
            return JsonDocument.Parse(json);
        }
        catch (JsonException error)
        {
            throw new WeaverException(
                $"assembly '{assemblyIdentity}' has invalid {rowKind} manifest JSON: " +
                error.Message,
                error);
        }
    }

    private static string RequireManifestKey(
        JsonElement row,
        string key,
        string assemblyIdentity,
        string rowKind)
    {
        if (!row.TryGetProperty(key, out JsonElement value))
        {
            throw new WeaverException(
                $"assembly '{assemblyIdentity}' {rowKind} row omits '{key}'.");
        }
        string text;
        if (string.Equals(key, "typeId", StringComparison.Ordinal))
        {
            if (value.ValueKind != JsonValueKind.Number ||
                !value.TryGetUInt64(out ulong typeId) || typeId == 0)
            {
                throw new WeaverException(
                    $"assembly '{assemblyIdentity}' {rowKind} row has invalid '{key}'.");
            }
            text = typeId.ToString(System.Globalization.CultureInfo.InvariantCulture);
        }
        else
        {
            text = value.ValueKind == JsonValueKind.String
                ? value.GetString() ?? string.Empty
                : string.Empty;
        }
        if (string.IsNullOrWhiteSpace(text))
        {
            throw new WeaverException(
                $"assembly '{assemblyIdentity}' {rowKind} row has invalid '{key}'.");
        }
        return text;
    }

    private static void RegisterManifestKey(
        Dictionary<string, string> owners,
        string value,
        string assemblyIdentity,
        string rowKind,
        string key)
    {
        if (owners.TryGetValue(value, out string? previous))
        {
            throw new WeaverException(
                $"{rowKind} manifest {key} '{value}' conflicts between assemblies " +
                $"'{previous}' and '{assemblyIdentity}'.");
        }
        owners.Add(value, assemblyIdentity);
    }

    private static void WriteCanonicalJson(Utf8JsonWriter writer, JsonElement value)
    {
        switch (value.ValueKind)
        {
            case JsonValueKind.Object:
                writer.WriteStartObject();
                foreach (JsonProperty property in value.EnumerateObject()
                             .OrderBy(property => property.Name, StringComparer.Ordinal))
                {
                    writer.WritePropertyName(property.Name);
                    WriteCanonicalJson(writer, property.Value);
                }
                writer.WriteEndObject();
                break;
            case JsonValueKind.Array:
                writer.WriteStartArray();
                foreach (JsonElement element in value.EnumerateArray())
                    WriteCanonicalJson(writer, element);
                writer.WriteEndArray();
                break;
            default:
                value.WriteTo(writer);
                break;
        }
    }

    private static void ValidateUniqueProperties(
        JsonElement value,
        string assemblyIdentity,
        string rowKind,
        string path)
    {
        if (value.ValueKind == JsonValueKind.Object)
        {
            var names = new HashSet<string>(StringComparer.Ordinal);
            foreach (JsonProperty property in value.EnumerateObject())
            {
                if (!names.Add(property.Name))
                {
                    throw new WeaverException(
                        $"assembly '{assemblyIdentity}' {rowKind} manifest repeats JSON property " +
                        $"'{property.Name}' at {path}.");
                }
                ValidateUniqueProperties(
                    property.Value,
                    assemblyIdentity,
                    rowKind,
                    path + "." + property.Name);
            }
            return;
        }
        if (value.ValueKind != JsonValueKind.Array)
            return;
        int index = 0;
        foreach (JsonElement element in value.EnumerateArray())
        {
            ValidateUniqueProperties(
                element,
                assemblyIdentity,
                rowKind,
                $"{path}[{index++}]");
        }
    }

    private sealed record ManifestRow(string Primary, string Secondary, JsonElement Value);
}
