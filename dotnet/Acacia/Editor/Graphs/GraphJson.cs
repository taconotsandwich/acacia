using System.Numerics;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Engine;

namespace Acacia.Editor.Graphs;

internal static partial class GraphJson
{
    private const string DescriptorUriPrefix = "acacia://descriptor/";

    // RFC 4122 URL namespace UUID: 6ba7b811-9dad-11d1-80b4-00c04fd430c8
    private static readonly byte[] UrlNamespaceBytes =
    {
        0x6b,
        0xa7,
        0xb8,
        0x11,
        0x9d,
        0xad,
        0x11,
        0xd1,
        0x80,
        0xb4,
        0x00,
        0xc0,
        0x4f,
        0xd4,
        0x30,
        0xc8,
    };

    internal static readonly JsonSerializerOptions Options = CreateOptions();

    private static JsonSerializerOptions CreateOptions()
    {
        var options = new JsonSerializerOptions
        {
            PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
            DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        };
        options.Converters.Add(new GraphIdConverter());
        options.Converters.Add(new GraphNodeIdConverter());
        options.Converters.Add(new NodeIdConverter());
        options.Converters.Add(new GraphPortIdConverter());
        options.Converters.Add(new GraphEdgeIdConverter());
        options.Converters.Add(new GraphVariableIdConverter());
        options.Converters.Add(new GraphGroupIdConverter());
        options.Converters.Add(new GraphNoteIdConverter());
        options.Converters.Add(new GraphTransactionIdConverter());
        options.Converters.Add(new GraphSessionIdConverter());
        options.Converters.Add(new AssetIdConverter());
        options.Converters.Add(new Vector2Converter());
        options.Converters.Add(new ColorConverter());
        options.Converters.Add(new RectConverter());
        options.Converters.Add(new ByteArrayIntListConverter());
        options.Converters.Add(new GraphCapabilitiesConverter());
        options.Converters.Add(new NodeCapabilitiesConverter());
        options.Converters.Add(new PortFlagsConverter());
        options.Converters.Add(new SnakeCaseEnumConverter<PortOrientation>());
        options.Converters.Add(new SnakeCaseEnumConverter<PortDirection>());
        options.Converters.Add(new SnakeCaseEnumConverter<PortCapacity>());
        options.Converters.Add(new SnakeCaseEnumConverter<VariableScope>());
        options.Converters.Add(new SnakeCaseEnumConverter<DiagnosticSeverity>());
        options.Converters.Add(new SnakeCaseEnumConverter<DynamicPortPolicy>());
        options.Converters.Add(new SnakeCaseEnumConverter<GraphLiveStatus>());
        options.Converters.Add(new SnakeCaseEnumConverter<GraphNodePreviewMode>());
        options.Converters.Add(new ClosedUnionConverterFactory<GraphElementId>(new GraphElementIdConverter()));
        options.Converters.Add(new ClosedUnionConverterFactory<GraphValue>(new GraphValueConverter()));
        options.Converters.Add(new ClosedUnionConverterFactory<ConnectionDecision>(new ConnectionDecisionConverter()));
        options.Converters.Add(new ClosedUnionConverterFactory<GraphContextTarget>(new GraphContextTargetConverter()));
        options.Converters.Add(
            new ClosedUnionConverterFactory<GraphNodePreviewPayload>(new GraphNodePreviewPayloadConverter())
        );
        options.Converters.Add(new ClosedUnionConverterFactory<GraphCommand>(new GraphCommandConverter()));
        options.Converters.Add(new GraphQuickFixConverter());
        options.Converters.Add(new GraphDiagnosticConverter());
        options.Converters.Add(new GraphDiagnosticsConverter());
        options.Converters.Add(new GraphActionOutcomeConverter());
        options.Converters.Add(new GraphLiveStateConverter());
        return options;
    }

    internal static string Serialize<T>(T value) => JsonSerializer.Serialize(value, Options);

    internal static JsonElement SerializeToElement<T>(T value) => JsonSerializer.SerializeToElement(value, Options);

    internal static T Deserialize<T>(string json) =>
        JsonSerializer.Deserialize<T>(json, Options) ?? throw new JsonException($"Expected non-null {typeof(T).Name}.");

    internal static T Deserialize<T>(JsonElement element) =>
        element.Deserialize<T>(Options) ?? throw new JsonException($"Expected non-null {typeof(T).Name}.");

    internal static Guid DescriptorIdForKey(string key)
    {
        var nameBytes = Encoding.UTF8.GetBytes(DescriptorUriPrefix + key);
        var buffer = new byte[UrlNamespaceBytes.Length + nameBytes.Length];
        UrlNamespaceBytes.CopyTo(buffer, 0);
        nameBytes.CopyTo(buffer, UrlNamespaceBytes.Length);
        var hash = SHA1.HashData(buffer);

        var rfcBytes = new byte[16];
        Array.Copy(hash, 0, rfcBytes, 0, 16);
        rfcBytes[6] = (byte)((rfcBytes[6] & 0x0F) | 0x50);
        rfcBytes[8] = (byte)((rfcBytes[8] & 0x3F) | 0x80);

        return new Guid(rfcBytes, bigEndian: true);
    }

    internal static EditorHostWireValue ToWireValue(JsonElement element) =>
        element.ValueKind switch
        {
            JsonValueKind.Null or JsonValueKind.Undefined => EditorHostWireValue.Null(),
            JsonValueKind.True => EditorHostWireValue.Bool(true),
            JsonValueKind.False => EditorHostWireValue.Bool(false),
            JsonValueKind.String => EditorHostWireValue.String(element.GetString() ?? string.Empty),
            JsonValueKind.Number => NumberToWireValue(element),
            JsonValueKind.Array => EditorHostWireValue.List(element.EnumerateArray().Select(ToWireValue).ToArray()),
            JsonValueKind.Object => EditorHostWireValue.Object(
                element
                    .EnumerateObject()
                    .ToDictionary(
                        property => property.Name,
                        property => ToWireValue(property.Value),
                        StringComparer.Ordinal
                    )
            ),
            _ => throw new InvalidOperationException($"Unsupported JSON value kind '{element.ValueKind}'."),
        };

    private static EditorHostWireValue NumberToWireValue(JsonElement element)
    {
        if (element.TryGetInt64(out var signed))
        {
            return EditorHostWireValue.I64(signed);
        }

        if (element.TryGetUInt64(out var unsigned))
        {
            return EditorHostWireValue.U64(unsigned);
        }

        return EditorHostWireValue.F64(element.GetDouble());
    }

    internal static JsonElement ToJsonElement(EditorHostWireValue wireValue)
    {
        using var document = JsonDocument.Parse(SerializeWireValue(wireValue));
        return document.RootElement.Clone();
    }

    private static string SerializeWireValue(EditorHostWireValue wireValue)
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            WriteWireValue(writer, wireValue);
        }

        return Encoding.UTF8.GetString(stream.ToArray());
    }

    private static void WriteWireValue(Utf8JsonWriter writer, EditorHostWireValue value)
    {
        switch (value.Kind)
        {
            case EditorHostWireValueKind.Null:
                writer.WriteNullValue();
                break;
            case EditorHostWireValueKind.Bool:
                writer.WriteBooleanValue(value.AsBool());
                break;
            case EditorHostWireValueKind.I64:
                writer.WriteNumberValue(value.AsI64());
                break;
            case EditorHostWireValueKind.U64:
                writer.WriteNumberValue(value.AsU64());
                break;
            case EditorHostWireValueKind.F64:
                writer.WriteNumberValue(value.AsF64());
                break;
            case EditorHostWireValueKind.String:
                writer.WriteStringValue(value.AsString());
                break;
            case EditorHostWireValueKind.List:
                writer.WriteStartArray();
                foreach (var item in value.AsList())
                {
                    WriteWireValue(writer, item);
                }

                writer.WriteEndArray();
                break;
            case EditorHostWireValueKind.Object:
                writer.WriteStartObject();
                foreach (var (key, item) in value.AsObject())
                {
                    writer.WritePropertyName(key);
                    WriteWireValue(writer, item);
                }

                writer.WriteEndObject();
                break;
            default:
                throw new InvalidOperationException($"Unsupported wire value kind '{value.Kind}'.");
        }
    }

    internal static (string Kind, string Id) ElementKindAndId(GraphElementId element) =>
        element switch
        {
            GraphElementId.Node node => ("node", node.Id.ToString()),
            GraphElementId.Port port => ("port", port.Id.ToString()),
            GraphElementId.Edge edge => ("edge", edge.Id.ToString()),
            GraphElementId.Variable variable => ("variable", variable.Id.ToString()),
            GraphElementId.Group group => ("group", group.Id.ToString()),
            GraphElementId.Note note => ("note", note.Id.ToString()),
            _ => throw new InvalidOperationException($"Unsupported GraphElementId '{element.GetType().Name}'."),
        };

    internal static GraphEditorSnapshot DecodeSnapshot(JsonElement value)
    {
        GraphSessionId? sessionId = null;
        if (value.TryGetProperty("sessionId", out var sessionProp) && sessionProp.ValueKind != JsonValueKind.Null)
        {
            var rawSession = ExpectString(sessionProp, "sessionId");
            if (!GraphSessionId.TryParse(rawSession, out var parsedSession))
            {
                throw Fail(
                    new GraphEditorError.InvalidSessionId(rawSession),
                    $"Invalid graph session id '{rawSession}'."
                );
            }

            sessionId = parsedSession;
        }

        var assetId = ParseAssetId(value, "assetId");
        var sourcePath = RequireString(value, "sourcePath");
        var sourceHash = RequireString(value, "sourceHash");
        var revision = RequireU64(value, "revision");
        var document = DecodeJsonField<GraphDocument>(value, "document");
        var view = DecodeViewState(RequireProperty(value, "view"));
        var diagnostics = DecodeJsonField<IReadOnlyList<GraphDiagnostic>>(value, "diagnostics");
        var importState = DecodeImportState(RequireProperty(value, "importState"));
        var nodeCreateOptions = DecodeCreateOptions(RequireProperty(value, "nodeCreateOptions"));

        return new GraphEditorSnapshot
        {
            SessionId = sessionId,
            AssetId = assetId,
            SourcePath = sourcePath,
            SourceHash = sourceHash,
            Revision = revision,
            Document = document,
            View = view,
            Diagnostics = diagnostics,
            ImportState = importState,
            NodeCreateOptions = nodeCreateOptions,
        };
    }

    internal static GraphViewState DecodeViewState(JsonElement value)
    {
        var panElement = RequireProperty(value, "pan");
        if (panElement.ValueKind != JsonValueKind.Array || panElement.GetArrayLength() != 2)
        {
            throw Fail(new GraphEditorError.UnexpectedValue("pan"), "Expected 2-element pan array.");
        }

        var pan = new Vector2(ReadFiniteFloat(panElement[0], "pan"), ReadFiniteFloat(panElement[1], "pan"));
        var zoom = ReadFiniteFloat(RequireProperty(value, "zoom"), "zoom");
        var selectionElement = RequireProperty(value, "selection");
        if (selectionElement.ValueKind != JsonValueKind.Array)
        {
            throw Fail(new GraphEditorError.UnexpectedValue("selection"), "Expected selection array.");
        }

        var selection = selectionElement.EnumerateArray().Select(DecodeElementId).ToArray();
        GraphElementId? primary = null;
        if (value.TryGetProperty("primary", out var primaryElement) && primaryElement.ValueKind != JsonValueKind.Null)
        {
            primary = DecodeElementId(primaryElement);
        }

        return new GraphViewState
        {
            Pan = pan,
            Zoom = zoom,
            Selection = selection,
            Primary = primary,
        };
    }

    internal static GraphEditOutcome DecodeEditOutcome(JsonElement value)
    {
        var rawTransaction = RequireString(value, "transactionId");
        if (!GraphTransactionId.TryParse(rawTransaction, out var transactionId))
        {
            throw Fail(
                new GraphEditorError.UnexpectedValue("transactionId"),
                $"Invalid graph transaction id '{rawTransaction}'."
            );
        }

        var revision = RequireU64(value, "revision");
        var createdElement = RequireProperty(value, "created");
        var affectedElement = RequireProperty(value, "affected");
        if (createdElement.ValueKind != JsonValueKind.Array)
        {
            throw Fail(new GraphEditorError.UnexpectedValue("created"), "Expected created array.");
        }

        if (affectedElement.ValueKind != JsonValueKind.Array)
        {
            throw Fail(new GraphEditorError.UnexpectedValue("affected"), "Expected affected array.");
        }

        return new GraphEditOutcome
        {
            TransactionId = transactionId,
            Revision = revision,
            Created = createdElement.EnumerateArray().Select(DecodeElementId).ToArray(),
            Affected = affectedElement.EnumerateArray().Select(DecodeElementId).ToArray(),
            ImportState = DecodeImportState(RequireProperty(value, "importState")),
        };
    }

    internal static IReadOnlyList<GraphSessionSummary> DecodeSessionSummaries(JsonElement value)
    {
        var sessionsElement = RequireProperty(value, "sessions");
        if (sessionsElement.ValueKind != JsonValueKind.Array)
        {
            throw Fail(new GraphEditorError.UnexpectedValue("sessions"), "Expected sessions array.");
        }

        var result = new List<GraphSessionSummary>(sessionsElement.GetArrayLength());
        foreach (var entry in sessionsElement.EnumerateArray())
        {
            result.Add(
                new GraphSessionSummary
                {
                    SessionId = ParseSessionId(entry, "sessionId"),
                    AssetId = ParseAssetId(entry, "assetId"),
                    SourcePath = RequireString(entry, "sourcePath"),
                    Domain = RequireString(entry, "domain"),
                    Revision = RequireU64(entry, "revision"),
                    Active = RequireBool(entry, "active"),
                }
            );
        }

        return result;
    }

    internal static GraphContextActionExecution DecodeActionExecution(JsonElement value)
    {
        GraphEditOutcome? edit = null;
        if (value.TryGetProperty("edit", out var editProp) && editProp.ValueKind != JsonValueKind.Null)
        {
            edit = DecodeEditOutcome(editProp);
        }

        AssetId? openAsset = null;
        if (value.TryGetProperty("openAsset", out var openAssetProp) && openAssetProp.ValueKind != JsonValueKind.Null)
        {
            var raw = ExpectString(openAssetProp, "openAsset");
            if (!AssetId.TryParse(raw, out var parsedAsset))
            {
                throw Fail(new GraphEditorError.InvalidAssetId(raw), $"Invalid graph asset id '{raw}'.");
            }

            openAsset = parsedAsset;
        }

        (GraphId Graph, GraphNodeId Node)? revealNode = null;
        if (value.TryGetProperty("revealNode", out var revealProp) && revealProp.ValueKind != JsonValueKind.Null)
        {
            var rawGraph = RequireString(revealProp, "graph");
            var rawNode = RequireString(revealProp, "node");
            if (!GraphId.TryParse(rawGraph, out var graphId))
            {
                throw Fail(new GraphEditorError.InvalidElementId(rawGraph), $"Invalid graph id '{rawGraph}'.");
            }

            if (!GraphNodeId.TryParse(rawNode, out var nodeId))
            {
                throw Fail(new GraphEditorError.InvalidElementId(rawNode), $"Invalid node id '{rawNode}'.");
            }

            revealNode = (graphId, nodeId);
        }

        string? message = null;
        if (value.TryGetProperty("message", out var messageProp) && messageProp.ValueKind != JsonValueKind.Null)
        {
            message = ExpectString(messageProp, "message");
        }

        return new GraphContextActionExecution
        {
            Edit = edit,
            OpenAsset = openAsset,
            RevealNode = revealNode,
            Message = message,
        };
    }

    internal static GraphSessionId ParseSessionId(JsonElement value, string field)
    {
        var raw = RequireString(value, field);
        if (!GraphSessionId.TryParse(raw, out var sessionId))
        {
            throw Fail(new GraphEditorError.InvalidSessionId(raw), $"Invalid graph session id '{raw}'.");
        }

        return sessionId;
    }

    internal static AssetId ParseAssetId(JsonElement value, string field)
    {
        var raw = RequireString(value, field);
        if (!AssetId.TryParse(raw, out var assetId))
        {
            throw Fail(new GraphEditorError.InvalidAssetId(raw), $"Invalid graph asset id '{raw}'.");
        }

        return assetId;
    }

    private static GraphImportState DecodeImportState(JsonElement value)
    {
        var status = RequireString(value, "status");
        return status switch
        {
            "NotAttempted" => new GraphImportState.NotAttempted(),
            "Imported" => new GraphImportState.Imported(),
            "Failed" => new GraphImportState.Failed(
                value.TryGetProperty("message", out var messageProp) && messageProp.ValueKind != JsonValueKind.Null
                    ? ExpectString(messageProp, "message")
                    : string.Empty
            ),
            _ => throw Fail(new GraphEditorError.UnexpectedValue("status"), $"Unexpected import status '{status}'."),
        };
    }

    private static IReadOnlyList<GraphNodeCreateOption> DecodeCreateOptions(JsonElement value)
    {
        if (value.ValueKind != JsonValueKind.Array)
        {
            throw Fail(new GraphEditorError.UnexpectedValue("nodeCreateOptions"), "Expected nodeCreateOptions array.");
        }

        var result = new List<GraphNodeCreateOption>(value.GetArrayLength());
        foreach (var entry in value.EnumerateArray())
        {
            result.Add(
                new GraphNodeCreateOption
                {
                    Kind = RequireString(entry, "kind"),
                    Label = RequireString(entry, "label"),
                    Category = RequireString(entry, "category"),
                }
            );
        }

        return result;
    }

    private static GraphElementId DecodeElementId(JsonElement value)
    {
        var kind = RequireString(value, "kind");
        var id = RequireString(value, "id");
        return kind switch
        {
            "node" when GraphNodeId.TryParse(id, out var nodeId) => new GraphElementId.Node(nodeId),
            "port" when GraphPortId.TryParse(id, out var portId) => new GraphElementId.Port(portId),
            "edge" when GraphEdgeId.TryParse(id, out var edgeId) => new GraphElementId.Edge(edgeId),
            "variable" when GraphVariableId.TryParse(id, out var variableId) => new GraphElementId.Variable(variableId),
            "group" when GraphGroupId.TryParse(id, out var groupId) => new GraphElementId.Group(groupId),
            "note" when GraphNoteId.TryParse(id, out var noteId) => new GraphElementId.Note(noteId),
            _ => throw Fail(
                new GraphEditorError.InvalidElementId($"{kind}:{id}"),
                $"Invalid graph element id '{kind}:{id}'."
            ),
        };
    }

    internal static T DecodeJsonField<T>(JsonElement value, string field)
    {
        var raw = RequireProperty(value, field);
        try
        {
            return Deserialize<T>(raw);
        }
        catch (Exception ex)
            when (ex is JsonException or FormatException or InvalidOperationException and not GraphEditorException)
        {
            throw Fail(new GraphEditorError.DecodeResponse(ex.Message), ex.Message, ex);
        }
    }

    private static JsonElement RequireProperty(JsonElement value, string field)
    {
        if (value.ValueKind == JsonValueKind.Object && value.TryGetProperty(field, out var property))
        {
            return property;
        }

        throw Fail(new GraphEditorError.MissingField(field), $"Graph route response is missing field '{field}'.");
    }

    private static string RequireString(JsonElement value, string field) =>
        ExpectString(RequireProperty(value, field), field);

    private static string ExpectString(JsonElement value, string field)
    {
        if (value.ValueKind == JsonValueKind.String)
        {
            return value.GetString() ?? string.Empty;
        }

        throw Fail(
            new GraphEditorError.UnexpectedValue(field),
            $"Graph route response has an unexpected value for '{field}'."
        );
    }

    private static ulong RequireU64(JsonElement value, string field)
    {
        var property = RequireProperty(value, field);
        if (property.ValueKind == JsonValueKind.Number && property.TryGetUInt64(out var number))
        {
            return number;
        }

        throw Fail(
            new GraphEditorError.UnexpectedValue(field),
            $"Graph route response has an unexpected value for '{field}'."
        );
    }

    private static bool RequireBool(JsonElement value, string field)
    {
        var property = RequireProperty(value, field);
        if (property.ValueKind is JsonValueKind.True or JsonValueKind.False)
        {
            return property.GetBoolean();
        }

        throw Fail(
            new GraphEditorError.UnexpectedValue(field),
            $"Graph route response has an unexpected value for '{field}'."
        );
    }

    private static float ReadFiniteFloat(JsonElement value, string field)
    {
        if (value.ValueKind == JsonValueKind.Number && value.TryGetDouble(out var number))
        {
            var floatValue = (float)number;
            if (float.IsFinite(floatValue))
            {
                return floatValue;
            }
        }

        throw Fail(
            new GraphEditorError.UnexpectedValue(field),
            $"Graph route response has an unexpected value for '{field}'."
        );
    }

    internal static GraphEditorException Fail(GraphEditorError error, string message, Exception? inner = null) =>
        new(error, message, inner);

    private sealed class ClosedUnionConverterFactory<TBase>(JsonConverter<TBase> inner) : JsonConverterFactory
        where TBase : class
    {
        public override bool CanConvert(Type typeToConvert) => typeof(TBase).IsAssignableFrom(typeToConvert);

        public override JsonConverter CreateConverter(Type typeToConvert, JsonSerializerOptions options)
        {
            if (typeToConvert == typeof(TBase))
            {
                return inner;
            }

            var adapterType = typeof(ClosedUnionVariantAdapter<,>).MakeGenericType(typeof(TBase), typeToConvert);
            return (JsonConverter)Activator.CreateInstance(adapterType, inner)!;
        }
    }

    private sealed class ClosedUnionVariantAdapter<TBase, TVariant>(JsonConverter<TBase> inner)
        : JsonConverter<TVariant>
        where TBase : class
        where TVariant : TBase
    {
        public override TVariant? Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            var value = inner.Read(ref reader, typeof(TBase), options);
            if (value is null)
            {
                return default;
            }

            if (value is TVariant typed)
            {
                return typed;
            }

            throw new JsonException($"Expected {typeof(TVariant).Name} but decoded {value.GetType().Name}.");
        }

        public override void Write(Utf8JsonWriter writer, TVariant value, JsonSerializerOptions options) =>
            inner.Write(writer, value, options);
    }
}
