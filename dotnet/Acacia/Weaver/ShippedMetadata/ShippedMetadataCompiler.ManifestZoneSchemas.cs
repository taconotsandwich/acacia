using System.Text;
using System.Text.Json;

namespace Acacia.Weaver.ShippedMetadata;

public static partial class ShippedMetadataCompiler
{
    private const string ZoneSchemaRowKind = "zone schema";

    private static readonly HashSet<string> ZoneValueKinds = new(StringComparer.Ordinal)
    {
        "Bool",
        "Int",
        "UInt",
        "Float",
        "Vector2",
        "Vector3",
        "Vector4",
        "Color",
        "Enum",
        "AssetReference",
        "NameReference",
    };

    private static readonly HashSet<string> ZoneFloatingKinds = new(StringComparer.Ordinal)
    {
        "Float",
        "Vector2",
        "Vector3",
        "Vector4",
        "Color",
    };

    private static string MergeZoneSchemaManifests(IEnumerable<(string AssemblyIdentity, string Json)> sources)
    {
        var schemas = new List<ManifestRow>();
        var typeOwners = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach ((string assemblyIdentity, string json) in sources)
        {
            using JsonDocument document = ParseManifest(json, assemblyIdentity, ZoneSchemaRowKind);
            JsonElement root = document.RootElement;
            ValidateUniqueProperties(root, assemblyIdentity, ZoneSchemaRowKind, "$root");
            if (root.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"assembly '{assemblyIdentity}' has an invalid zone schema manifest.");
            RequireExactProperties(root, ["schemaVersion", "schemas"], "zone schema manifest root");
            if (
                !root.GetProperty("schemaVersion").TryGetInt32(out int schema)
                || schema != ManifestSchema
                || root.GetProperty("schemas").ValueKind != JsonValueKind.Array
            )
            {
                throw new WeaverException(
                    $"assembly '{assemblyIdentity}' has an invalid zone schema manifest; "
                        + $"expected schema {ManifestSchema} with a 'schemas' array."
                );
            }
            foreach (JsonElement entry in root.GetProperty("schemas").EnumerateArray())
            {
                ValidateZoneSchemaRow(entry, assemblyIdentity);
                string typeName = RequireManifestKey(entry, "typeName", assemblyIdentity, ZoneSchemaRowKind);
                RegisterManifestKey(typeOwners, typeName, assemblyIdentity, ZoneSchemaRowKind, "typeName");
                schemas.Add(new ManifestRow(typeName, string.Empty, entry.Clone()));
            }
        }

        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartObject();
            writer.WriteNumber("schemaVersion", ManifestSchema);
            writer.WritePropertyName("schemas");
            writer.WriteStartArray();
            foreach (ManifestRow row in schemas.OrderBy(item => item.Primary, StringComparer.Ordinal))
                WriteCanonicalJson(writer, row.Value);
            writer.WriteEndArray();
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(stream.ToArray()) + "\n";
    }

    private static void ValidateZoneSchemaRow(JsonElement schema, string assemblyIdentity)
    {
        if (schema.ValueKind != JsonValueKind.Object)
            throw new WeaverException($"assembly '{assemblyIdentity}' zone schema row is not an object.");
        RequireExactProperties(schema, ["typeName", "resolveMode", "fields"], "zone schema row");
        string typeName = RequireManifestKey(schema, "typeName", assemblyIdentity, ZoneSchemaRowKind);
        string resolveMode = RequireManifestKey(schema, "resolveMode", assemblyIdentity, ZoneSchemaRowKind);
        if (resolveMode is not ("Ordered" or "Normalized"))
        {
            throw new WeaverException(
                $"assembly '{assemblyIdentity}' zone schema '{typeName}' has unknown resolveMode '{resolveMode}'."
            );
        }
        JsonElement fields = schema.GetProperty("fields");
        if (fields.ValueKind != JsonValueKind.Array)
            throw new WeaverException($"assembly '{assemblyIdentity}' zone schema '{typeName}' omits fields.");
        var names = new HashSet<string>(StringComparer.Ordinal);
        foreach (JsonElement field in fields.EnumerateArray())
            ValidateZoneFieldRow(field, assemblyIdentity, typeName, names);
    }

    private static void ValidateZoneFieldRow(
        JsonElement field,
        string assemblyIdentity,
        string typeName,
        HashSet<string> seenNames
    )
    {
        if (field.ValueKind != JsonValueKind.Object)
            throw new WeaverException($"assembly '{assemblyIdentity}' zone schema '{typeName}' has non-object field.");
        RequireExactProperties(
            field,
            ["name", "valueKind", "blend", "label", "units", "range", "enumValues", "assetType", "nameScope"],
            "zone schema field"
        );
        string name = RequireManifestKey(field, "name", assemblyIdentity, ZoneSchemaRowKind);
        if (name.Any(c => !(c is >= 'a' and <= 'z' or >= '0' and <= '9' or '_')) || !seenNames.Add(name))
        {
            throw new WeaverException(
                $"assembly '{assemblyIdentity}' zone schema '{typeName}' field '{name}' is invalid or duplicated."
            );
        }
        string kind = RequireManifestKey(field, "valueKind", assemblyIdentity, ZoneSchemaRowKind);
        if (!ZoneValueKinds.Contains(kind))
            throw new WeaverException($"zone schema '{typeName}' field '{name}' has unknown valueKind '{kind}'.");
        string blend = RequireManifestKey(field, "blend", assemblyIdentity, ZoneSchemaRowKind);
        if (blend is not ("Lerp" or "Step") || (blend == "Lerp" && !ZoneFloatingKinds.Contains(kind)))
        {
            throw new WeaverException(
                $"zone schema '{typeName}' field '{name}' has invalid blend '{blend}' for kind '{kind}'."
            );
        }
        if (
            field.GetProperty("label").ValueKind != JsonValueKind.String
            || field.GetProperty("units").ValueKind != JsonValueKind.String
        )
        {
            throw new WeaverException($"zone schema '{typeName}' field '{name}' label/units must be strings.");
        }
        ValidateZoneFieldConstraints(field, typeName, name, kind);
    }

    private static void ValidateZoneFieldConstraints(JsonElement field, string typeName, string name, string kind)
    {
        JsonElement assetType = field.GetProperty("assetType");
        JsonElement nameScope = field.GetProperty("nameScope");
        bool hasAssetType = assetType.ValueKind == JsonValueKind.String && !string.IsNullOrEmpty(assetType.GetString());
        bool hasNameScope = nameScope.ValueKind == JsonValueKind.String && !string.IsNullOrEmpty(nameScope.GetString());
        if (
            (kind == "AssetReference") != hasAssetType
            || (kind != "AssetReference" && assetType.ValueKind != JsonValueKind.Null)
            || (kind == "NameReference") != hasNameScope
            || (kind != "NameReference" && nameScope.ValueKind != JsonValueKind.Null)
        )
        {
            throw new WeaverException($"zone schema '{typeName}' field '{name}' reference constraint mismatch.");
        }

        JsonElement range = field.GetProperty("range");
        if (range.ValueKind != JsonValueKind.Null)
        {
            if (kind is "Bool" or "AssetReference" or "NameReference" || range.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"zone schema '{typeName}' field '{name}' has invalid range.");
            RequireExactProperties(range, ["min", "max"], "zone schema field range");
            double? min = ReadFiniteBound(range.GetProperty("min"), typeName, name);
            double? max = ReadFiniteBound(range.GetProperty("max"), typeName, name);
            if (min > max)
                throw new WeaverException($"zone schema '{typeName}' field '{name}' range min > max.");
        }

        JsonElement enumValues = field.GetProperty("enumValues");
        if (enumValues.ValueKind != JsonValueKind.Array)
            throw new WeaverException($"zone schema '{typeName}' field '{name}' enumValues must be an array.");
        int count = enumValues.GetArrayLength();
        if ((kind == "Enum") == (count == 0))
            throw new WeaverException($"zone schema '{typeName}' field '{name}' enumValues mismatches valueKind.");
        var enumNames = new HashSet<string>(StringComparer.Ordinal);
        var enumNums = new HashSet<int>();
        foreach (JsonElement entry in enumValues.EnumerateArray())
        {
            if (entry.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"zone schema '{typeName}' field '{name}' has non-object enum entry.");
            RequireExactProperties(entry, ["name", "value"], "zone enum entry");
            string entryName =
                entry.GetProperty("name").ValueKind == JsonValueKind.String
                    ? entry.GetProperty("name").GetString() ?? string.Empty
                    : string.Empty;
            if (
                string.IsNullOrEmpty(entryName)
                || !entry.GetProperty("value").TryGetInt32(out int entryValue)
                || !enumNames.Add(entryName)
                || !enumNums.Add(entryValue)
            )
            {
                throw new WeaverException($"zone schema '{typeName}' field '{name}' has invalid enum domain.");
            }
        }
    }

    private static double? ReadFiniteBound(JsonElement element, string typeName, string fieldName)
    {
        if (element.ValueKind == JsonValueKind.Null)
            return null;
        if (
            element.ValueKind != JsonValueKind.Number
            || !element.TryGetDouble(out double value)
            || !double.IsFinite(value)
        )
        {
            throw new WeaverException($"zone schema '{typeName}' field '{fieldName}' range bound must be finite.");
        }
        return value;
    }
}
