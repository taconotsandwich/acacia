using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Numerics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Launcher;
using Acacia.Editor.Packages;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor;

internal static partial class NativeEditorHostWire
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        Converters = { new EditorHostWireValueJsonConverter() },
    };

    public static string SerializeRequest(
        EditorHostRequest request,
        NativeEditorHostEntityMap? entities = null)
    {
        var wireRequest = new WireRequest(
            request.Api,
            ToWireArguments(request.Api, request.Arguments, entities),
            request.ExpectsResult);
        return JsonSerializer.Serialize(wireRequest, JsonOptions);
    }

    public static EditorHostResponse DeserializeResponse(
        string responseJson,
        Type? expectedType,
        NativeEditorHostEntityMap? entities = null)
    {
        WireResponse? response;
        try
        {
            response = JsonSerializer.Deserialize<WireResponse>(responseJson, JsonOptions);
        }
        catch (JsonException ex)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                $"Native editor host returned invalid response JSON: {ex.Message}");
        }

        if (response is null)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                "Native editor host returned an empty response.");
        }

        if (response.Error is not null)
        {
            return EditorHostResponse.Failure(
                MapErrorKind(response.Error.Kind),
                response.Error.Message);
        }

        if (expectedType is null)
        {
            return EditorHostResponse.Success();
        }

        try
        {
            return EditorHostResponse.Success(ToClrValue(response.Value, expectedType, entities));
        }
        catch (Exception ex) when (ex is ArgumentException or FormatException or InvalidOperationException)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidReturnType,
                $"Native editor host returned an invalid {expectedType.FullName}: {ex.Message}");
        }
    }

    private static IReadOnlyDictionary<string, EditorHostWireValue> ToWireArguments(
        string api,
        IReadOnlyDictionary<string, object?> arguments,
        NativeEditorHostEntityMap? entities)
    {
        var wireArguments = new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal);
        foreach (var (name, value) in arguments)
        {
            if (api == "Acacia.Editor.Assets.EditorAssets.Import"
                && name == "options"
                && value is AssetImportOptions options)
            {
                wireArguments["force"] = EditorHostWireValue.Bool(options.Force);
                if (!string.IsNullOrWhiteSpace(options.ImporterId))
                {
                    wireArguments["importerId"] = EditorHostWireValue.String(options.ImporterId);
                }

                if (options.Settings is not null)
                {
                    wireArguments["settings"] = EditorHostWireValue.Object(
                        options.Settings.ToDictionary(
                            pair => pair.Key,
                            pair => EditorHostWireValue.String(pair.Value),
                            StringComparer.Ordinal));
                }

                continue;
            }

            wireArguments[name] = FromClrValue(value, entities);
        }

        return wireArguments;
    }

    private static EditorHostWireValue FromClrValue(
        object? value,
        NativeEditorHostEntityMap? entities = null) =>
        value switch
        {
            null => EditorHostWireValue.Null(),
            bool typed => EditorHostWireValue.Bool(typed),
            string typed => EditorHostWireValue.String(typed),
            AssetId typed => EditorHostWireValue.String(typed.ToString()),
            NodeRef typed => EditorHostWireValue.String(typed.ToString()),
            WorldDocumentId typed => EditorHostWireValue.String(typed.ToString()),
            BuildProfileId typed => EditorHostWireValue.String(typed.ToString()),
            WorldDocument typed => EditorHostWireValue.String(typed.Id.ToString()),
            EntityRef typed => EditorHostWireValue.String(entities?.HostIdFor(typed) ?? typed.ToString()),
            ComponentTypeRef typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["stableId"] = EditorHostWireValue.String(typed.StableId ?? string.Empty),
                    ["displayName"] = EditorHostWireValue.String(typed.DisplayName ?? string.Empty),
                }),
            PropertyPath typed => EditorHostWireValue.String(typed.Value ?? string.Empty),
            PropertyValue typed => PropertyValueWireValue(typed, entities),
            InspectorEditorDescriptor typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["id"] = EditorHostWireValue.String(typed.Id),
                    ["componentType"] = FromClrValue(typed.ComponentType, entities),
                    ["displayName"] = EditorHostWireValue.String(typed.DisplayName),
                    ["priority"] = EditorHostWireValue.I64(typed.Priority),
                }),
            EditorTransform typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["position"] = ToWireVector3(typed.Position),
                    ["rotation"] = ToWireQuaternion(typed.Rotation),
                    ["scale"] = ToWireVector3(typed.Scale),
                }),
            EditorTransform2D typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["position"] = ToWireVector2(typed.Position),
                    ["rotation"] = EditorHostWireValue.F64(typed.Rotation),
                    ["scale"] = ToWireVector2(typed.Scale),
                }),
            NodeCreateOptions typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["name"] = EditorHostWireValue.String(typed.Name),
                    ["parent"] = typed.Parent is { } parent
                        ? EditorHostWireValue.String(parent.ToString())
                        : EditorHostWireValue.Null(),
                    ["transform"] = typed.Transform is { } transform
                        ? FromClrValue(transform, entities)
                        : EditorHostWireValue.Null(),
                    ["dimension"] = EditorHostWireValue.String(NodeDimensionWireKey(typed.Dimension)),
                }),
            NodeDeleteOptions typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["keepChildren"] = EditorHostWireValue.Bool(typed.KeepChildren),
                }),
            BuildProfile typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["id"] = EditorHostWireValue.String(typed.Id.ToString()),
                    ["name"] = EditorHostWireValue.String(typed.Name),
                    ["target"] = EditorHostWireValue.String(typed.Target.ToString()),
                    ["configuration"] = EditorHostWireValue.String(typed.Configuration.ToString()),
                    ["outputPath"] = EditorHostWireValue.String(typed.OutputPath),
                    ["startupNodeAsset"] = EditorHostWireValue.String(typed.StartupNodeAsset),
                    ["development"] = EditorHostWireValue.Bool(typed.Development),
                    ["aot"] = EditorHostWireValue.Bool(typed.Aot),
                }),
            BuildOptions typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["clean"] = EditorHostWireValue.Bool(typed.Clean),
                    ["runAfterBuild"] = EditorHostWireValue.Bool(typed.RunAfterBuild),
                    ["waitForCompletion"] = EditorHostWireValue.Bool(typed.WaitForCompletion),
                }),
            ReparentOptions typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["mode"] = EditorHostWireValue.String(typed.Mode.ToString()),
                    ["siblingIndex"] = typed.SiblingIndex is { } siblingIndex
                        ? EditorHostWireValue.I64(siblingIndex)
                        : EditorHostWireValue.Null(),
                }),
            AssetSearchQuery typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["text"] = EditorHostWireValue.String(typed.Text),
                    ["folder"] = typed.Folder is { } folder
                        ? EditorHostWireValue.String(folder)
                        : EditorHostWireValue.Null(),
                    ["typeName"] = typed.TypeName is { } typeName
                        ? EditorHostWireValue.String(typeName)
                        : EditorHostWireValue.Null(),
                    ["labels"] = typed.Labels is { } labels
                        ? EditorHostWireValue.List(labels.Select(EditorHostWireValue.String).ToArray())
                        : EditorHostWireValue.Null(),
                }),
            ConsoleLogFilter typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["minimumLevel"] = typed.MinimumLevel is { } minimumLevel
                        ? EditorHostWireValue.String(minimumLevel.ToString())
                        : EditorHostWireValue.Null(),
                    ["search"] = typed.Search is { } search
                        ? EditorHostWireValue.String(search)
                        : EditorHostWireValue.Null(),
                    ["category"] = typed.Category is { } category
                        ? EditorHostWireValue.String(category)
                        : EditorHostWireValue.Null(),
                    ["includeCollapsed"] = EditorHostWireValue.Bool(typed.IncludeCollapsed),
                }),
            LauncherSettings typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["defaultProjectDirectory"] = EditorHostWireValue.String(typed.DefaultProjectDirectory),
                    ["theme"] = EditorHostWireValue.String(typed.Theme.ToString()),
                }),
            NewProjectOptions typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["name"] = EditorHostWireValue.String(typed.Name),
                    ["location"] = EditorHostWireValue.String(typed.Location),
                    ["templateId"] = EditorHostWireValue.String(typed.TemplateId),
                }),
            ImportedAssetOutput typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["asset"] = EditorHostWireValue.String(typed.Asset.ToString()),
                    ["path"] = EditorHostWireValue.String(typed.Path),
                    ["typeName"] = EditorHostWireValue.String(typed.TypeName),
                }),
            IReadOnlyList<ImportedAssetOutput> typed => EditorHostWireValue.List(
                typed.Select(output => FromClrValue(output, entities)).ToArray()),
            IReadOnlyList<NodeRef> typed => EditorHostWireValue.List(
                typed.Select(node => EditorHostWireValue.String(node.ToString())).ToArray()),
            IReadOnlyList<EntityRef> typed => EditorHostWireValue.List(
                typed.Select(entity => EditorHostWireValue.String(
                    entities?.HostIdFor(entity) ?? entity.ToString())).ToArray()),
            IReadOnlyList<string> typed => EditorHostWireValue.List(
                typed.Select(EditorHostWireValue.String).ToArray()),
            byte typed => EditorHostWireValue.U64(typed),
            ushort typed => EditorHostWireValue.U64(typed),
            uint typed => EditorHostWireValue.U64(typed),
            ulong typed => EditorHostWireValue.U64(typed),
            sbyte typed => EditorHostWireValue.I64(typed),
            short typed => EditorHostWireValue.I64(typed),
            int typed => EditorHostWireValue.I64(typed),
            long typed => EditorHostWireValue.I64(typed),
            float typed => EditorHostWireValue.F64(typed),
            double typed => EditorHostWireValue.F64(typed),
            Version typed => EditorHostWireValue.String(typed.ToString()),
            Enum typed => EditorHostWireValue.String(typed.ToString()),
            Type typed => EditorHostWireValue.String(typed.AssemblyQualifiedName ?? typed.FullName ?? typed.Name),
            AssetImportOptions typed => AssetImportOptionsValue(typed),
            AssetRefreshOptions typed => AssetRefreshOptionsValue(typed),
            IReadOnlyDictionary<string, string> typed => EditorHostWireValue.Object(
                typed.ToDictionary(
                    pair => pair.Key,
                    pair => EditorHostWireValue.String(pair.Value),
                    StringComparer.Ordinal)),
            _ => throw new NotSupportedException(
                $"Editor host argument type {value.GetType().FullName} is not supported by the native transport."),
        };

    private static EditorHostWireValue ToWireVector3(Vector3 value) =>
        EditorHostWireValue.List(new[]
        {
            EditorHostWireValue.F64(value.X),
            EditorHostWireValue.F64(value.Y),
            EditorHostWireValue.F64(value.Z),
        });

    private static EditorHostWireValue ToWireVector2(Vector2 value) =>
        EditorHostWireValue.List(new[]
        {
            EditorHostWireValue.F64(value.X),
            EditorHostWireValue.F64(value.Y),
        });

    private static EditorHostWireValue ToWireVector4(Vector4 value) =>
        EditorHostWireValue.List(new[]
        {
            EditorHostWireValue.F64(value.X),
            EditorHostWireValue.F64(value.Y),
            EditorHostWireValue.F64(value.Z),
            EditorHostWireValue.F64(value.W),
        });

    private static EditorHostWireValue ToWireQuaternion(Quaternion value) =>
        EditorHostWireValue.List(new[]
        {
            EditorHostWireValue.F64(value.X),
            EditorHostWireValue.F64(value.Y),
            EditorHostWireValue.F64(value.Z),
            EditorHostWireValue.F64(value.W),
        });

    // The lowercase serialized dimension key the host reads, matching the node
    // file format and behaviour manifest vocabulary exactly.
    private static string NodeDimensionWireKey(NodeDimension dimension) => dimension switch
    {
        NodeDimension.General => "general",
        NodeDimension.D2 => "2d",
        NodeDimension.D3 => "3d",
        _ => throw new ArgumentOutOfRangeException(nameof(dimension), dimension, "unknown node dimension"),
    };
}

internal enum EditorHostWireValueKind
{
    Null,
    Bool,
    I64,
    U64,
    F64,
    String,
    List,
    Object,
}

[JsonConverter(typeof(EditorHostWireValueJsonConverter))]
internal sealed class EditorHostWireValue
{
    private EditorHostWireValue(EditorHostWireValueKind kind, object? value)
    {
        Kind = kind;
        Value = value;
    }

    public EditorHostWireValueKind Kind { get; }

    public object? Value { get; }

    public static EditorHostWireValue Null() => new(EditorHostWireValueKind.Null, null);

    public static EditorHostWireValue Bool(bool value) => new(EditorHostWireValueKind.Bool, value);

    public static EditorHostWireValue I64(long value) => new(EditorHostWireValueKind.I64, value);

    public static EditorHostWireValue U64(ulong value) => new(EditorHostWireValueKind.U64, value);

    public static EditorHostWireValue F64(double value) => new(EditorHostWireValueKind.F64, value);

    public static EditorHostWireValue String(string value) => new(EditorHostWireValueKind.String, value);

    public static EditorHostWireValue List(IReadOnlyList<EditorHostWireValue> value) =>
        new(EditorHostWireValueKind.List, value);

    public static EditorHostWireValue Object(IReadOnlyDictionary<string, EditorHostWireValue> value) =>
        new(EditorHostWireValueKind.Object, value);

    public string AsString() =>
        Value as string
            ?? throw new InvalidOperationException($"expected string, got {Kind}");

    public bool AsBool() =>
        Value is bool typed
            ? typed
            : throw new InvalidOperationException($"expected bool, got {Kind}");

    public long AsI64() =>
        Value switch
        {
            long typed => typed,
            ulong typed when typed <= long.MaxValue => checked((long)typed),
            _ => throw new InvalidOperationException($"expected integer, got {Kind}"),
        };

    public ulong AsU64() =>
        Value switch
        {
            ulong typed => typed,
            long typed when typed >= 0 => checked((ulong)typed),
            _ => throw new InvalidOperationException($"expected unsigned integer, got {Kind}"),
        };

    public double AsF64() =>
        Value switch
        {
            double typed => typed,
            long typed => typed,
            ulong typed => typed,
            _ => throw new InvalidOperationException($"expected number, got {Kind}"),
        };

    public IReadOnlyList<EditorHostWireValue> AsList() =>
        Value as IReadOnlyList<EditorHostWireValue>
            ?? throw new InvalidOperationException($"expected list, got {Kind}");

    public IReadOnlyDictionary<string, EditorHostWireValue> AsObject() =>
        Value as IReadOnlyDictionary<string, EditorHostWireValue>
            ?? throw new InvalidOperationException($"expected object, got {Kind}");
}

internal sealed class EditorHostWireValueJsonConverter : JsonConverter<EditorHostWireValue>
{
    public override EditorHostWireValue Read(
        ref Utf8JsonReader reader,
        Type typeToConvert,
        JsonSerializerOptions options)
    {
        if (reader.TokenType == JsonTokenType.String)
        {
            var variant = reader.GetString();
            if (variant == "Null")
            {
                return EditorHostWireValue.Null();
            }
        }

        if (reader.TokenType != JsonTokenType.StartObject)
        {
            throw new JsonException("Expected editor host value variant object.");
        }

        reader.Read();
        if (reader.TokenType != JsonTokenType.PropertyName)
        {
            throw new JsonException("Expected editor host value variant name.");
        }

        var variantName = reader.GetString()
            ?? throw new JsonException("Expected editor host value variant name.");
        reader.Read();
        var value = variantName switch
        {
            "Bool" => EditorHostWireValue.Bool(reader.GetBoolean()),
            "I64" => EditorHostWireValue.I64(reader.GetInt64()),
            "U64" => EditorHostWireValue.U64(reader.GetUInt64()),
            "F64" => EditorHostWireValue.F64(reader.GetDouble()),
            "String" => EditorHostWireValue.String(reader.GetString() ?? string.Empty),
            "List" => EditorHostWireValue.List(
                JsonSerializer.Deserialize<List<EditorHostWireValue>>(ref reader, options)
                    ?? throw new JsonException("Expected editor host list value.")),
            "Object" => EditorHostWireValue.Object(
                JsonSerializer.Deserialize<Dictionary<string, EditorHostWireValue>>(ref reader, options)
                    ?? throw new JsonException("Expected editor host object value.")),
            _ => throw new JsonException($"Unknown editor host value variant '{variantName}'."),
        };

        reader.Read();
        if (reader.TokenType != JsonTokenType.EndObject)
        {
            throw new JsonException("Expected editor host value variant object to end.");
        }

        return value;
    }

    public override void Write(
        Utf8JsonWriter writer,
        EditorHostWireValue value,
        JsonSerializerOptions options)
    {
        if (value.Kind == EditorHostWireValueKind.Null)
        {
            writer.WriteStringValue("Null");
            return;
        }

        writer.WriteStartObject();
        switch (value.Kind)
        {
            case EditorHostWireValueKind.Bool:
                writer.WriteBoolean("Bool", value.AsBool());
                break;
            case EditorHostWireValueKind.I64:
                writer.WriteNumber("I64", value.AsI64());
                break;
            case EditorHostWireValueKind.U64:
                writer.WriteNumber("U64", value.AsU64());
                break;
            case EditorHostWireValueKind.F64:
                writer.WriteNumber("F64", (double)value.Value!);
                break;
            case EditorHostWireValueKind.String:
                writer.WriteString("String", value.AsString());
                break;
            case EditorHostWireValueKind.List:
                writer.WritePropertyName("List");
                JsonSerializer.Serialize(writer, value.AsList(), options);
                break;
            case EditorHostWireValueKind.Object:
                writer.WritePropertyName("Object");
                JsonSerializer.Serialize(writer, value.AsObject(), options);
                break;
            default:
                throw new JsonException($"Unsupported editor host value kind '{value.Kind}'.");
        }

        writer.WriteEndObject();
    }
}
