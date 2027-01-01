using System.Numerics;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Engine;

namespace Acacia.Editor.Graphs;

internal static partial class GraphJson
{
    private static string ReadDescriptorKey(JsonElement element)
    {
        if (element.ValueKind == JsonValueKind.String)
        {
            return element.GetString() ?? string.Empty;
        }

        if (element.ValueKind == JsonValueKind.Object && element.TryGetProperty("key", out var keyProp))
        {
            return keyProp.GetString() ?? string.Empty;
        }

        throw new JsonException("Expected DescriptorRef object or string key.");
    }

    private static void WriteDescriptorRefObject(Utf8JsonWriter writer, string key)
    {
        writer.WriteStartObject();
        writer.WriteString("id", DescriptorIdForKey(key).ToString("D"));
        writer.WriteString("key", key);
        writer.WriteEndObject();
    }

    private sealed class GraphElementIdConverter : JsonConverter<GraphElementId>
    {
        public override GraphElementId Read(
            ref Utf8JsonReader reader,
            Type typeToConvert,
            JsonSerializerOptions options
        )
        {
            using var doc = JsonDocument.ParseValue(ref reader);
            var root = doc.RootElement;
            var kind = root.GetProperty("kind").GetString() ?? string.Empty;
            var id = root.GetProperty("id").GetString() ?? string.Empty;
            return kind switch
            {
                "node" => new GraphElementId.Node(GraphNodeId.Parse(id)),
                "port" => new GraphElementId.Port(GraphPortId.Parse(id)),
                "edge" => new GraphElementId.Edge(GraphEdgeId.Parse(id)),
                "variable" => new GraphElementId.Variable(GraphVariableId.Parse(id)),
                "group" => new GraphElementId.Group(GraphGroupId.Parse(id)),
                "note" => new GraphElementId.Note(GraphNoteId.Parse(id)),
                _ => throw new JsonException($"Unknown GraphElementId kind '{kind}'."),
            };
        }

        public override void Write(Utf8JsonWriter writer, GraphElementId value, JsonSerializerOptions options)
        {
            var (kind, id) = ElementKindAndId(value);
            writer.WriteStartObject();
            writer.WriteString("kind", kind);
            writer.WriteString("id", id);
            writer.WriteEndObject();
        }
    }

    private sealed class GraphValueConverter : JsonConverter<GraphValue>
    {
        public override GraphValue Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            using var doc = JsonDocument.ParseValue(ref reader);
            var root = doc.RootElement;
            var kind = root.GetProperty("kind").GetString() ?? string.Empty;
            var val = root.GetProperty("value");
            return kind switch
            {
                "bool" => new GraphValue.Bool(val.GetBoolean()),
                "i64" => new GraphValue.Int64(val.GetInt64()),
                "u64" => new GraphValue.UInt64(val.GetUInt64()),
                "f64" => new GraphValue.Double(val.GetDouble()),
                "string" => new GraphValue.String(val.GetString() ?? string.Empty),
                "enum" => new GraphValue.Enum(val.GetString() ?? string.Empty),
                "flags" => new GraphValue.Flags(
                    val.EnumerateArray().Select(item => item.GetString() ?? string.Empty).ToArray()
                ),
                "vec2" => new GraphValue.Vector2(val[0].GetDouble(), val[1].GetDouble()),
                "vec3" => new GraphValue.Vector3(val[0].GetDouble(), val[1].GetDouble(), val[2].GetDouble()),
                "vec4" => new GraphValue.Vector4(
                    val[0].GetDouble(),
                    val[1].GetDouble(),
                    val[2].GetDouble(),
                    val[3].GetDouble()
                ),
                "color" => new GraphValue.Color(
                    val[0].GetDouble(),
                    val[1].GetDouble(),
                    val[2].GetDouble(),
                    val[3].GetDouble()
                ),
                "rect" => new GraphValue.Rect(
                    val[0].GetDouble(),
                    val[1].GetDouble(),
                    val[2].GetDouble(),
                    val[3].GetDouble()
                ),
                "asset" => new GraphValue.Asset(
                    val.Deserialize<GraphAssetValue>(options) ?? throw new JsonException("Expected GraphAssetValue.")
                ),
                "graph" => new GraphValue.Graph(GraphId.Parse(val.GetString() ?? string.Empty)),
                "node" => new GraphValue.Node(GraphNodeId.Parse(val.GetString() ?? string.Empty)),
                "variable" => new GraphValue.Variable(GraphVariableId.Parse(val.GetString() ?? string.Empty)),
                "list" => new GraphValue.List(
                    val.Deserialize<GraphListValue>(options) ?? throw new JsonException("Expected GraphListValue.")
                ),
                "map" => new GraphValue.Map(
                    val.Deserialize<GraphMapValue>(options) ?? throw new JsonException("Expected GraphMapValue.")
                ),
                "opaque" => new GraphValue.Opaque(val.Clone()),
                _ => throw new JsonException($"Unknown GraphValue kind '{kind}'."),
            };
        }

        public override void Write(Utf8JsonWriter writer, GraphValue value, JsonSerializerOptions options)
        {
            writer.WriteStartObject();
            switch (value)
            {
                case GraphValue.Bool v:
                    writer.WriteString("kind", "bool");
                    writer.WriteBoolean("value", v.Value);
                    break;
                case GraphValue.Int64 v:
                    writer.WriteString("kind", "i64");
                    writer.WriteNumber("value", v.Value);
                    break;
                case GraphValue.UInt64 v:
                    writer.WriteString("kind", "u64");
                    writer.WriteNumber("value", v.Value);
                    break;
                case GraphValue.Double v:
                    writer.WriteString("kind", "f64");
                    writer.WriteNumber("value", v.Value);
                    break;
                case GraphValue.String v:
                    writer.WriteString("kind", "string");
                    writer.WriteString("value", v.Value);
                    break;
                case GraphValue.Enum v:
                    writer.WriteString("kind", "enum");
                    writer.WriteString("value", v.Value);
                    break;
                case GraphValue.Flags v:
                    writer.WriteString("kind", "flags");
                    writer.WritePropertyName("value");
                    JsonSerializer.Serialize(writer, v.Value, options);
                    break;
                case GraphValue.Vector2 v:
                    writer.WriteString("kind", "vec2");
                    WriteDoubleArray(writer, v.X, v.Y);
                    break;
                case GraphValue.Vector3 v:
                    writer.WriteString("kind", "vec3");
                    WriteDoubleArray(writer, v.X, v.Y, v.Z);
                    break;
                case GraphValue.Vector4 v:
                    writer.WriteString("kind", "vec4");
                    WriteDoubleArray(writer, v.X, v.Y, v.Z, v.W);
                    break;
                case GraphValue.Color v:
                    writer.WriteString("kind", "color");
                    WriteDoubleArray(writer, v.R, v.G, v.B, v.A);
                    break;
                case GraphValue.Rect v:
                    writer.WriteString("kind", "rect");
                    WriteDoubleArray(writer, v.X, v.Y, v.Width, v.Height);
                    break;
                case GraphValue.Asset v:
                    writer.WriteString("kind", "asset");
                    writer.WritePropertyName("value");
                    JsonSerializer.Serialize(writer, v.Value, options);
                    break;
                case GraphValue.Graph v:
                    writer.WriteString("kind", "graph");
                    writer.WriteString("value", v.Value.ToString());
                    break;
                case GraphValue.Node v:
                    writer.WriteString("kind", "node");
                    writer.WriteString("value", v.Value.ToString());
                    break;
                case GraphValue.Variable v:
                    writer.WriteString("kind", "variable");
                    writer.WriteString("value", v.Value.ToString());
                    break;
                case GraphValue.List v:
                    writer.WriteString("kind", "list");
                    writer.WritePropertyName("value");
                    JsonSerializer.Serialize(writer, v.Value, options);
                    break;
                case GraphValue.Map v:
                    writer.WriteString("kind", "map");
                    writer.WritePropertyName("value");
                    JsonSerializer.Serialize(writer, v.Value, options);
                    break;
                case GraphValue.Opaque v:
                    writer.WriteString("kind", "opaque");
                    writer.WritePropertyName("value");
                    v.Value.WriteTo(writer);
                    break;
                default:
                    throw new JsonException($"Unsupported GraphValue '{value.GetType().Name}'.");
            }

            writer.WriteEndObject();
        }

        private static void WriteDoubleArray(Utf8JsonWriter writer, params double[] values)
        {
            writer.WritePropertyName("value");
            writer.WriteStartArray();
            for (var i = 0; i < values.Length; i++)
            {
                writer.WriteNumberValue(values[i]);
            }

            writer.WriteEndArray();
        }
    }

    private sealed class ConnectionDecisionConverter : JsonConverter<ConnectionDecision>
    {
        public override ConnectionDecision Read(
            ref Utf8JsonReader reader,
            Type typeToConvert,
            JsonSerializerOptions options
        )
        {
            if (reader.TokenType == JsonTokenType.String)
            {
                var value = reader.GetString();
                if (string.Equals(value, "allowed", StringComparison.Ordinal))
                {
                    return new ConnectionDecision.Allowed();
                }

                throw new JsonException($"Unknown ConnectionDecision '{value}'.");
            }

            using var doc = JsonDocument.ParseValue(ref reader);
            var rejected = doc.RootElement.GetProperty("rejected");
            return new ConnectionDecision.Rejected(
                rejected.GetProperty("code").GetString() ?? string.Empty,
                rejected.GetProperty("message").GetString() ?? string.Empty
            );
        }

        public override void Write(Utf8JsonWriter writer, ConnectionDecision value, JsonSerializerOptions options)
        {
            switch (value)
            {
                case ConnectionDecision.Allowed:
                    writer.WriteStringValue("allowed");
                    break;
                case ConnectionDecision.Rejected rejected:
                    writer.WriteStartObject();
                    writer.WritePropertyName("rejected");
                    writer.WriteStartObject();
                    writer.WriteString("code", rejected.Code);
                    writer.WriteString("message", rejected.Message);
                    writer.WriteEndObject();
                    writer.WriteEndObject();
                    break;
                default:
                    throw new JsonException($"Unsupported ConnectionDecision '{value.GetType().Name}'.");
            }
        }
    }

    private sealed class GraphContextTargetConverter : JsonConverter<GraphContextTarget>
    {
        public override GraphContextTarget Read(
            ref Utf8JsonReader reader,
            Type typeToConvert,
            JsonSerializerOptions options
        )
        {
            using var doc = JsonDocument.ParseValue(ref reader);
            var root = doc.RootElement;
            if (root.TryGetProperty("canvas", out var canvas))
            {
                var position = canvas.GetProperty("position").Deserialize<Vector2>(options);
                return new GraphContextTarget.Canvas(position);
            }

            if (root.TryGetProperty("node", out var node))
            {
                return new GraphContextTarget.Node(GraphNodeId.Parse(node.GetString() ?? string.Empty));
            }

            if (root.TryGetProperty("edge", out var edge))
            {
                return new GraphContextTarget.Edge(GraphEdgeId.Parse(edge.GetString() ?? string.Empty));
            }

            if (root.TryGetProperty("port", out var port))
            {
                return new GraphContextTarget.Port(GraphPortId.Parse(port.GetString() ?? string.Empty));
            }

            if (root.TryGetProperty("selection", out var selection))
            {
                var elements = selection.Deserialize<IReadOnlyList<GraphElementId>>(options)
                    ?? Array.Empty<GraphElementId>();
                return new GraphContextTarget.Selection(elements);
            }

            throw new JsonException("Unknown GraphContextTarget variant.");
        }

        public override void Write(Utf8JsonWriter writer, GraphContextTarget value, JsonSerializerOptions options)
        {
            writer.WriteStartObject();
            switch (value)
            {
                case GraphContextTarget.Canvas canvas:
                    writer.WritePropertyName("canvas");
                    writer.WriteStartObject();
                    writer.WritePropertyName("position");
                    JsonSerializer.Serialize(writer, canvas.Position, options);
                    writer.WriteEndObject();
                    break;
                case GraphContextTarget.Node node:
                    writer.WriteString("node", node.Id.ToString());
                    break;
                case GraphContextTarget.Edge edge:
                    writer.WriteString("edge", edge.Id.ToString());
                    break;
                case GraphContextTarget.Port port:
                    writer.WriteString("port", port.Id.ToString());
                    break;
                case GraphContextTarget.Selection selection:
                    writer.WritePropertyName("selection");
                    JsonSerializer.Serialize(writer, selection.Elements, options);
                    break;
                default:
                    throw new JsonException($"Unsupported GraphContextTarget '{value.GetType().Name}'.");
            }

            writer.WriteEndObject();
        }
    }

    private sealed class GraphNodePreviewPayloadConverter : JsonConverter<GraphNodePreviewPayload>
    {
        public override GraphNodePreviewPayload Read(
            ref Utf8JsonReader reader,
            Type typeToConvert,
            JsonSerializerOptions options
        )
        {
            using var doc = JsonDocument.ParseValue(ref reader);
            var root = doc.RootElement;
            var kind = root.GetProperty("kind").GetString() ?? string.Empty;
            return kind switch
            {
                "pending" => new GraphNodePreviewPayload.Pending(),
                "rgba8" => new GraphNodePreviewPayload.Rgba8(
                    root.GetProperty("width").GetInt32(),
                    root.GetProperty("height").GetInt32(),
                    root.GetProperty("pixels").Deserialize<byte[]>(options) ?? Array.Empty<byte>()
                ),
                "summary" => new GraphNodePreviewPayload.Summary(
                    root.GetProperty("text").GetString() ?? string.Empty,
                    root.GetProperty("detail").GetString() ?? string.Empty
                ),
                "unavailable" => new GraphNodePreviewPayload.Unavailable(),
                "failed" => new GraphNodePreviewPayload.Failed(root.GetProperty("message").GetString() ?? string.Empty),
                _ => throw new JsonException($"Unknown GraphNodePreviewPayload kind '{kind}'."),
            };
        }

        public override void Write(Utf8JsonWriter writer, GraphNodePreviewPayload value, JsonSerializerOptions options)
        {
            writer.WriteStartObject();
            switch (value)
            {
                case GraphNodePreviewPayload.Pending:
                    writer.WriteString("kind", "pending");
                    break;
                case GraphNodePreviewPayload.Rgba8 rgba8:
                    writer.WriteString("kind", "rgba8");
                    writer.WriteNumber("width", rgba8.Width);
                    writer.WriteNumber("height", rgba8.Height);
                    writer.WritePropertyName("pixels");
                    JsonSerializer.Serialize(writer, rgba8.Pixels, options);
                    break;
                case GraphNodePreviewPayload.Summary summary:
                    writer.WriteString("kind", "summary");
                    writer.WriteString("text", summary.Text);
                    writer.WriteString("detail", summary.Detail);
                    break;
                case GraphNodePreviewPayload.Unavailable:
                    writer.WriteString("kind", "unavailable");
                    break;
                case GraphNodePreviewPayload.Failed failed:
                    writer.WriteString("kind", "failed");
                    writer.WriteString("message", failed.Message);
                    break;
                default:
                    throw new JsonException($"Unsupported GraphNodePreviewPayload '{value.GetType().Name}'.");
            }

            writer.WriteEndObject();
        }
    }

    private sealed class GraphQuickFixConverter : JsonConverter<GraphQuickFix>
    {
        public override GraphQuickFix Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            using var doc = JsonDocument.ParseValue(ref reader);
            var root = doc.RootElement;
            return new GraphQuickFix
            {
                Key = ReadDescriptorKey(root.GetProperty("key")),
                Label = root.GetProperty("label").GetString() ?? string.Empty,
            };
        }

        public override void Write(Utf8JsonWriter writer, GraphQuickFix value, JsonSerializerOptions options)
        {
            writer.WriteStartObject();
            writer.WritePropertyName("key");
            WriteDescriptorRefObject(writer, value.Key);
            writer.WriteString("label", value.Label);
            writer.WriteEndObject();
        }
    }

    private sealed class GraphDiagnosticConverter : JsonConverter<GraphDiagnostic>
    {
        public override GraphDiagnostic Read(
            ref Utf8JsonReader reader,
            Type typeToConvert,
            JsonSerializerOptions options
        )
        {
            using var doc = JsonDocument.ParseValue(ref reader);
            var root = doc.RootElement;
            var severity = root.GetProperty("severity").Deserialize<DiagnosticSeverity>(options);
            var code = root.GetProperty("code").GetString() ?? string.Empty;
            var message = root.GetProperty("message").GetString() ?? string.Empty;
            GraphElementId? element =
                root.TryGetProperty("element", out var elementProp) && elementProp.ValueKind != JsonValueKind.Null
                    ? elementProp.Deserialize<GraphElementId>(options)
                    : null;
            string? property =
                root.TryGetProperty("property", out var propertyProp) && propertyProp.ValueKind != JsonValueKind.Null
                    ? ReadDescriptorKey(propertyProp)
                    : null;
            IReadOnlyList<GraphQuickFix> fixes =
                root.TryGetProperty("fixes", out var fixesProp) && fixesProp.ValueKind != JsonValueKind.Null
                    ? fixesProp.Deserialize<IReadOnlyList<GraphQuickFix>>(options) ?? Array.Empty<GraphQuickFix>()
                    : Array.Empty<GraphQuickFix>();
            return new GraphDiagnostic
            {
                Severity = severity,
                Code = code,
                Message = message,
                Element = element,
                Property = property,
                Fixes = fixes,
            };
        }

        public override void Write(Utf8JsonWriter writer, GraphDiagnostic value, JsonSerializerOptions options)
        {
            writer.WriteStartObject();
            writer.WritePropertyName("severity");
            JsonSerializer.Serialize(writer, value.Severity, options);
            writer.WriteString("code", value.Code);
            writer.WriteString("message", value.Message);
            if (value.Element is not null)
            {
                writer.WritePropertyName("element");
                JsonSerializer.Serialize(writer, value.Element, options);
            }

            if (value.Property is not null)
            {
                writer.WritePropertyName("property");
                WriteDescriptorRefObject(writer, value.Property);
            }

            if (value.Fixes.Count > 0)
            {
                writer.WritePropertyName("fixes");
                JsonSerializer.Serialize(writer, value.Fixes, options);
            }

            writer.WriteEndObject();
        }
    }

    private sealed class GraphDiagnosticsConverter : JsonConverter<GraphDiagnostics>
    {
        public override GraphDiagnostics Read(
            ref Utf8JsonReader reader,
            Type typeToConvert,
            JsonSerializerOptions options
        )
        {
            var list = JsonSerializer.Deserialize<List<GraphDiagnostic>>(ref reader, options) ?? new();
            var diagnostics = new GraphDiagnostics();
            diagnostics.AddRange(list);
            return diagnostics;
        }

        public override void Write(Utf8JsonWriter writer, GraphDiagnostics value, JsonSerializerOptions options) =>
            JsonSerializer.Serialize<IReadOnlyList<GraphDiagnostic>>(writer, value.ToArray(), options);
    }

    private sealed class GraphActionOutcomeConverter : JsonConverter<GraphActionOutcome>
    {
        public override GraphActionOutcome Read(
            ref Utf8JsonReader reader,
            Type typeToConvert,
            JsonSerializerOptions options
        )
        {
            using var doc = JsonDocument.ParseValue(ref reader);
            var root = doc.RootElement;
            IReadOnlyList<GraphCommand> commands =
                root.TryGetProperty("commands", out var cmdProp) && cmdProp.ValueKind != JsonValueKind.Null
                    ? cmdProp.Deserialize<IReadOnlyList<GraphCommand>>(options) ?? Array.Empty<GraphCommand>()
                    : Array.Empty<GraphCommand>();
            AssetId? openAsset =
                root.TryGetProperty("open_asset", out var assetProp) && assetProp.ValueKind != JsonValueKind.Null
                    ? assetProp.Deserialize<AssetId>(options)
                    : null;
            (GraphId, GraphNodeId)? revealNode = null;
            if (root.TryGetProperty("reveal_node", out var revealProp) && revealProp.ValueKind == JsonValueKind.Array)
            {
                revealNode = (
                    GraphId.Parse(revealProp[0].GetString() ?? string.Empty),
                    GraphNodeId.Parse(revealProp[1].GetString() ?? string.Empty)
                );
            }

            string? message =
                root.TryGetProperty("message", out var msgProp) && msgProp.ValueKind != JsonValueKind.Null
                    ? msgProp.GetString()
                    : null;
            return new GraphActionOutcome
            {
                Commands = commands,
                OpenAsset = openAsset,
                RevealNode = revealNode,
                Message = message,
            };
        }

        public override void Write(Utf8JsonWriter writer, GraphActionOutcome value, JsonSerializerOptions options)
        {
            writer.WriteStartObject();
            if (value.Commands.Count > 0)
            {
                writer.WritePropertyName("commands");
                JsonSerializer.Serialize(writer, value.Commands, options);
            }

            if (value.OpenAsset is { } asset)
            {
                writer.WritePropertyName("open_asset");
                JsonSerializer.Serialize(writer, asset, options);
            }

            if (value.RevealNode is { } reveal)
            {
                writer.WritePropertyName("reveal_node");
                writer.WriteStartArray();
                writer.WriteStringValue(reveal.Graph.ToString());
                writer.WriteStringValue(reveal.Node.ToString());
                writer.WriteEndArray();
            }

            if (value.Message is not null)
            {
                writer.WriteString("message", value.Message);
            }

            writer.WriteEndObject();
        }
    }

    private sealed class GraphLiveStateConverter : JsonConverter<GraphLiveState>
    {
        public override GraphLiveState Read(
            ref Utf8JsonReader reader,
            Type typeToConvert,
            JsonSerializerOptions options
        )
        {
            using var doc = JsonDocument.ParseValue(ref reader);
            var root = doc.RootElement;
            return new GraphLiveState
            {
                Active = root.TryGetProperty("active", out var active) && active.GetBoolean(),
                Frame = root.TryGetProperty("frame", out var frame) ? frame.GetUInt64() : 0,
                Targets =
                    root.TryGetProperty("targets", out var targets) && targets.ValueKind == JsonValueKind.Array
                        ? targets.Deserialize<IReadOnlyList<GraphLiveTarget>>(options) ?? Array.Empty<GraphLiveTarget>()
                        : Array.Empty<GraphLiveTarget>(),
                Target = ReadNullableNodeId(root, "target"),
                PinnedTarget = ReadNullableNodeId(root, "pinned_target", "pinnedTarget"),
                Stale = root.TryGetProperty("stale", out var stale) && stale.GetBoolean(),
                RunningRevision = ReadNullableU64(root, "running_revision", "runningRevision"),
                AuthoredRevision = ReadNullableU64(root, "authored_revision", "authoredRevision"),
                Nodes =
                    root.TryGetProperty("nodes", out var nodes) && nodes.ValueKind == JsonValueKind.Object
                        ? nodes.Deserialize<Dictionary<GraphNodeId, GraphNodeLiveState>>(options)
                            ?? new Dictionary<GraphNodeId, GraphNodeLiveState>()
                        : new Dictionary<GraphNodeId, GraphNodeLiveState>(),
                Edges =
                    root.TryGetProperty("edges", out var edges) && edges.ValueKind == JsonValueKind.Object
                        ? edges.Deserialize<Dictionary<GraphEdgeId, GraphEdgeLiveState>>(options)
                            ?? new Dictionary<GraphEdgeId, GraphEdgeLiveState>()
                        : new Dictionary<GraphEdgeId, GraphEdgeLiveState>(),
                Diagnostic =
                    root.TryGetProperty("diagnostic", out var diag) && diag.ValueKind == JsonValueKind.String
                        ? diag.GetString()
                        : null,
            };
        }

        public override void Write(Utf8JsonWriter writer, GraphLiveState value, JsonSerializerOptions options)
        {
            writer.WriteStartObject();
            writer.WriteBoolean("active", value.Active);
            writer.WriteNumber("frame", value.Frame);
            writer.WritePropertyName("targets");
            JsonSerializer.Serialize(writer, value.Targets, options);
            WriteNullableNodeId(writer, "target", value.Target);
            WriteNullableNodeId(writer, "pinned_target", value.PinnedTarget);
            writer.WriteBoolean("stale", value.Stale);
            WriteNullableU64(writer, "running_revision", value.RunningRevision);
            WriteNullableU64(writer, "authored_revision", value.AuthoredRevision);
            writer.WritePropertyName("nodes");
            JsonSerializer.Serialize(writer, value.Nodes, options);
            writer.WritePropertyName("edges");
            JsonSerializer.Serialize(writer, value.Edges, options);
            if (value.Diagnostic is null)
            {
                writer.WriteNull("diagnostic");
            }
            else
            {
                writer.WriteString("diagnostic", value.Diagnostic);
            }

            writer.WriteEndObject();
        }

        private static NodeId? ReadNullableNodeId(JsonElement root, params string[] names)
        {
            foreach (var name in names)
            {
                if (root.TryGetProperty(name, out var prop) && prop.ValueKind == JsonValueKind.String)
                {
                    return new NodeId(Guid.Parse(prop.GetString() ?? string.Empty));
                }
            }

            return null;
        }

        private static ulong? ReadNullableU64(JsonElement root, params string[] names)
        {
            foreach (var name in names)
            {
                if (root.TryGetProperty(name, out var prop) && prop.ValueKind == JsonValueKind.Number)
                {
                    return prop.GetUInt64();
                }
            }

            return null;
        }

        private static void WriteNullableNodeId(Utf8JsonWriter writer, string name, NodeId? value)
        {
            if (value is { } node)
            {
                writer.WriteString(name, node.Value.ToString("D"));
            }
            else
            {
                writer.WriteNull(name);
            }
        }

        private static void WriteNullableU64(Utf8JsonWriter writer, string name, ulong? value)
        {
            if (value is { } number)
            {
                writer.WriteNumber(name, number);
            }
            else
            {
                writer.WriteNull(name);
            }
        }
    }
}
