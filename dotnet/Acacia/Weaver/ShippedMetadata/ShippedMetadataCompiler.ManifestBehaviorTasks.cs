using System.Text;
using System.Text.Json;

namespace Acacia.Weaver.ShippedMetadata;

public static partial class ShippedMetadataCompiler
{
    /// <summary>
    /// The schema version of the behavior task manifest: the one each assembly's source
    /// generator writes and the merged manifest the editor reads.
    /// </summary>
    internal const int BehaviorTaskManifestSchemaVersion = 0;

    private const string BehaviorTaskRowKind = "behavior task";
    private const string BehaviorLeafRowKind = "behavior leaf";

    private static readonly HashSet<string> BehaviorTaskFieldKinds = new(StringComparer.Ordinal)
    {
        "bool",
        "int",
        "float",
        "string",
        "choice",
        "assetRef",
        "identifier",
    };

    private static readonly HashSet<string> BehaviorLeafKinds = new(StringComparer.Ordinal)
    {
        "condition",
        "task",
        "action",
    };

    /// <summary>
    /// Merges the leaves each assembly declares for graph authoring: task types keyed by
    /// their stable identifiers, and method leaves keyed by owner, name and kind.
    /// </summary>
    private static string MergeBehaviorTaskManifests(IEnumerable<(string AssemblyIdentity, string Json)> sources)
    {
        var tasks = new List<ManifestRow>();
        var leaves = new List<ManifestRow>();
        var taskOwners = new Dictionary<string, string>(StringComparer.Ordinal);
        var leafOwners = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach ((string assemblyIdentity, string json) in sources)
        {
            using JsonDocument document = ParseManifest(json, assemblyIdentity, BehaviorTaskRowKind);
            JsonElement root = document.RootElement;
            ValidateUniqueProperties(root, assemblyIdentity, BehaviorTaskRowKind, "$root");
            if (root.ValueKind != JsonValueKind.Object)
            {
                throw new WeaverException($"assembly '{assemblyIdentity}' has an invalid behavior task manifest.");
            }
            RequireExactProperties(root, ["schemaVersion", "tasks", "leaves"], "behavior task manifest root");
            if (
                !root.GetProperty("schemaVersion").TryGetInt32(out int schema)
                || schema != BehaviorTaskManifestSchemaVersion
                || root.GetProperty("tasks").ValueKind != JsonValueKind.Array
                || root.GetProperty("leaves").ValueKind != JsonValueKind.Array
            )
            {
                throw new WeaverException(
                    $"assembly '{assemblyIdentity}' has an invalid behavior task manifest; "
                        + $"expected schema {BehaviorTaskManifestSchemaVersion} with 'tasks' and 'leaves' arrays."
                );
            }

            foreach (JsonElement task in root.GetProperty("tasks").EnumerateArray())
            {
                ValidateBehaviorTaskRow(task, assemblyIdentity);
                string id = RequireManifestKey(task, "id", assemblyIdentity, BehaviorTaskRowKind);
                RegisterManifestKey(taskOwners, id, assemblyIdentity, BehaviorTaskRowKind, "id");
                tasks.Add(new ManifestRow(id, string.Empty, task.Clone()));
            }

            foreach (JsonElement leaf in root.GetProperty("leaves").EnumerateArray())
            {
                RequireManifestObject(leaf, assemblyIdentity, BehaviorLeafRowKind);
                RequireExactProperties(
                    leaf,
                    ["owner", "name", "kind", "signature", "category", "tooltip"],
                    "behavior leaf manifest row"
                );
                string owner = RequireManifestKey(leaf, "owner", assemblyIdentity, BehaviorLeafRowKind);
                string name = RequireManifestKey(leaf, "name", assemblyIdentity, BehaviorLeafRowKind);
                string kind = RequireManifestKey(leaf, "kind", assemblyIdentity, BehaviorLeafRowKind);
                if (!BehaviorLeafKinds.Contains(kind))
                {
                    throw new WeaverException(
                        $"assembly '{assemblyIdentity}' behavior leaf '{owner}.{name}' has unknown kind '{kind}'."
                    );
                }
                RegisterManifestKey(
                    leafOwners,
                    $"{owner}.{name} ({kind})",
                    assemblyIdentity,
                    BehaviorLeafRowKind,
                    "leaf"
                );
                leaves.Add(new ManifestRow(owner, name + "\n" + kind, leaf.Clone()));
            }
        }

        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartObject();
            writer.WriteNumber("schemaVersion", BehaviorTaskManifestSchemaVersion);
            WriteSortedRows(writer, "tasks", tasks);
            WriteSortedRows(writer, "leaves", leaves);
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(stream.ToArray()) + "\n";
    }

    private static void ValidateBehaviorTaskRow(JsonElement task, string assemblyIdentity)
    {
        RequireManifestObject(task, assemblyIdentity, BehaviorTaskRowKind);
        RequireExactProperties(
            task,
            ["id", "fullName", "name", "category", "tooltip", "fields"],
            "behavior task manifest row"
        );
        if (task.GetProperty("fields").ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException($"assembly '{assemblyIdentity}' behavior task row has invalid 'fields'.");
        }
        foreach (JsonElement field in task.GetProperty("fields").EnumerateArray())
        {
            RequireManifestObject(field, assemblyIdentity, "behavior task field");
            RequireProperties(
                field,
                ["name", "kind", "required"],
                ["default", "assetType", "enumType", "values", "identifierType", "choices", "claim"],
                "behavior task field"
            );
            string kind = RequireManifestKey(field, "kind", assemblyIdentity, "behavior task field");
            if (!BehaviorTaskFieldKinds.Contains(kind))
            {
                throw new WeaverException(
                    $"assembly '{assemblyIdentity}' behavior task field has unknown kind '{kind}'."
                );
            }
            // A required field has no default to fall back on; every other field names its own.
            JsonValueKind required = field.GetProperty("required").ValueKind;
            bool hasDefault = field.TryGetProperty("default", out _);
            if (
                required is not (JsonValueKind.True or JsonValueKind.False)
                || (required == JsonValueKind.True) == hasDefault
            )
            {
                throw new WeaverException(
                    $"assembly '{assemblyIdentity}' behavior task field must have a default "
                        + "exactly when it is not required."
                );
            }
        }
    }

    private static void RequireManifestObject(JsonElement row, string assemblyIdentity, string rowKind)
    {
        if (row.ValueKind != JsonValueKind.Object)
        {
            throw new WeaverException($"assembly '{assemblyIdentity}' has a non-object {rowKind} manifest row.");
        }
    }

    private static void WriteSortedRows(Utf8JsonWriter writer, string arrayName, List<ManifestRow> rows)
    {
        writer.WritePropertyName(arrayName);
        writer.WriteStartArray();
        foreach (
            ManifestRow row in rows.OrderBy(row => row.Primary, StringComparer.Ordinal)
                .ThenBy(row => row.Secondary, StringComparer.Ordinal)
        )
        {
            WriteCanonicalJson(writer, row.Value);
        }
        writer.WriteEndArray();
    }
}
