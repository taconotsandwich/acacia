using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace Acacia.Weaver;

public static partial class ShippedMetadataCompiler
{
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
