using System.Numerics;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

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
                "node" => new GraphElementId.Node(NodeId.Parse(id)),
                "port" => new GraphElementId.Port(PortId.Parse(id)),
                "edge" => new GraphElementId.Edge(EdgeId.Parse(id)),
                "variable" => new GraphElementId.Variable(VariableId.Parse(id)),
                "group" => new GraphElementId.Group(GroupId.Parse(id)),
                "note" => new GraphElementId.Note(NoteId.Parse(id)),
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
                "i64" => new GraphValue.I64(val.GetInt64()),
                "u64" => new GraphValue.U64(val.GetUInt64()),
                "f64" => new GraphValue.F64(val.GetDouble()),
                "string" => new GraphValue.String(val.GetString() ?? string.Empty),
                "enum" => new GraphValue.Enum(val.GetString() ?? string.Empty),
                "flags" => new GraphValue.Flags(
                    val.EnumerateArray().Select(item => item.GetString() ?? string.Empty).ToArray()
                ),
                "vec2" => new GraphValue.Vec2(val[0].GetDouble(), val[1].GetDouble()),
                "vec3" => new GraphValue.Vec3(val[0].GetDouble(), val[1].GetDouble(), val[2].GetDouble()),
                "vec4" => new GraphValue.Vec4(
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
                "node" => new GraphValue.Node(NodeId.Parse(val.GetString() ?? string.Empty)),
                "variable" => new GraphValue.Variable(VariableId.Parse(val.GetString() ?? string.Empty)),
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
                case GraphValue.I64 v:
                    writer.WriteString("kind", "i64");
                    writer.WriteNumber("value", v.Value);
                    break;
                case GraphValue.U64 v:
                    writer.WriteString("kind", "u64");
                    writer.WriteNumber("value", v.Value);
                    break;
                case GraphValue.F64 v:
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
                case GraphValue.Vec2 v:
                    writer.WriteString("kind", "vec2");
                    WriteDoubleArray(writer, v.X, v.Y);
                    break;
                case GraphValue.Vec3 v:
                    writer.WriteString("kind", "vec3");
                    WriteDoubleArray(writer, v.X, v.Y, v.Z);
                    break;
                case GraphValue.Vec4 v:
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
                return new GraphContextTarget.Node(NodeId.Parse(node.GetString() ?? string.Empty));
            }

            if (root.TryGetProperty("edge", out var edge))
            {
                return new GraphContextTarget.Edge(EdgeId.Parse(edge.GetString() ?? string.Empty));
            }

            if (root.TryGetProperty("port", out var port))
            {
                return new GraphContextTarget.Port(PortId.Parse(port.GetString() ?? string.Empty));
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
                    root.GetProperty("width").GetUInt32(),
                    root.GetProperty("height").GetUInt32(),
                    root.GetProperty("pixels").Deserialize<byte[]>(options) ?? Array.Empty<byte>()
                ),
                "summary" => new GraphNodePreviewPayload.Summary(
                    root.GetProperty("text").GetString() ?? string.Empty,
                    root.GetProperty("detail").GetString() ?? string.Empty
                ),
                "unavailable" => new GraphNodePreviewPayload.Unavailable(),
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
                default:
                    throw new JsonException($"Unsupported GraphNodePreviewPayload '{value.GetType().Name}'.");
            }

            writer.WriteEndObject();
        }
    }

    private sealed class GraphCommandConverter : JsonConverter<GraphCommand>
    {
        public override GraphCommand Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            using var doc = JsonDocument.ParseValue(ref reader);
            var root = doc.RootElement;
            var enumerator = root.EnumerateObject();
            if (!enumerator.MoveNext())
            {
                throw new JsonException("Empty GraphCommand object.");
            }

            var variant = enumerator.Current.Name;
            var body = enumerator.Current.Value;
            return variant switch
            {
                "CreateNode" => new GraphCommand.CreateNode(body.GetProperty("node").Deserialize<GraphNode>(options)!),
                "DeleteElements" => new GraphCommand.DeleteElements(
                    body.GetProperty("elements").Deserialize<IReadOnlyList<GraphElementId>>(options)!
                ),
                "MoveNodes" => new GraphCommand.MoveNodes(
                    body.GetProperty("positions").Deserialize<Dictionary<NodeId, Vector2>>(options)!
                ),
                "ResizeNode" => new GraphCommand.ResizeNode(
                    NodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    ReadNullable<Vector2>(body, "size", options)
                ),
                "SetNodeProperty" => new GraphCommand.SetNodeProperty(
                    NodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    body.GetProperty("property").GetString() ?? string.Empty,
                    ReadNullableRef<GraphValue>(body, "value", options)
                ),
                "SetNodeParent" => new GraphCommand.SetNodeParent(
                    NodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    ReadNullable<NodeId>(body, "parent", options),
                    ReadNullable<int>(body, "order", options)
                ),
                "ReorderChildren" => new GraphCommand.ReorderChildren(
                    NodeId.Parse(body.GetProperty("parent").GetString() ?? string.Empty),
                    body.GetProperty("children").Deserialize<IReadOnlyList<NodeId>>(options)!
                ),
                "CreatePort" => new GraphCommand.CreatePort(
                    NodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    body.GetProperty("port").Deserialize<GraphPort>(options)!
                ),
                "RemovePort" => new GraphCommand.RemovePort(
                    NodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    PortId.Parse(body.GetProperty("port").GetString() ?? string.Empty)
                ),
                "ReorderPort" => new GraphCommand.ReorderPort(
                    NodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    PortId.Parse(body.GetProperty("port").GetString() ?? string.Empty),
                    body.GetProperty("order").GetInt32()
                ),
                "SetPortDefault" => new GraphCommand.SetPortDefault(
                    NodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    PortId.Parse(body.GetProperty("port").GetString() ?? string.Empty),
                    ReadNullableRef<GraphValue>(body, "value", options)
                ),
                "Connect" => new GraphCommand.Connect(body.GetProperty("edge").Deserialize<GraphEdge>(options)!),
                "ReplaceConnection" => new GraphCommand.ReplaceConnection(
                    body.GetProperty("edge").Deserialize<GraphEdge>(options)!
                ),
                "Disconnect" => new GraphCommand.Disconnect(
                    EdgeId.Parse(body.GetProperty("edge").GetString() ?? string.Empty)
                ),
                "SetEdgeProperty" => new GraphCommand.SetEdgeProperty(
                    EdgeId.Parse(body.GetProperty("edge").GetString() ?? string.Empty),
                    body.GetProperty("property").GetString() ?? string.Empty,
                    ReadNullableRef<GraphValue>(body, "value", options)
                ),
                "CreateVariable" => new GraphCommand.CreateVariable(
                    body.GetProperty("variable").Deserialize<GraphVariable>(options)!
                ),
                "RenameVariable" => new GraphCommand.RenameVariable(
                    VariableId.Parse(body.GetProperty("variable").GetString() ?? string.Empty),
                    body.GetProperty("name").GetString() ?? string.Empty
                ),
                "SetVariableDefault" => new GraphCommand.SetVariableDefault(
                    VariableId.Parse(body.GetProperty("variable").GetString() ?? string.Empty),
                    ReadNullableRef<GraphValue>(body, "value", options)
                ),
                "DeleteVariable" => new GraphCommand.DeleteVariable(
                    VariableId.Parse(body.GetProperty("variable").GetString() ?? string.Empty)
                ),
                "SetGraphSetting" => new GraphCommand.SetGraphSetting(
                    body.GetProperty("setting").GetString() ?? string.Empty,
                    ReadNullableRef<GraphValue>(body, "value", options)
                ),
                "CreateGroup" => new GraphCommand.CreateGroup(
                    body.GetProperty("group").Deserialize<GraphGroup>(options)!
                ),
                "MoveIntoGroup" => new GraphCommand.MoveIntoGroup(
                    GroupId.Parse(body.GetProperty("group").GetString() ?? string.Empty),
                    body.GetProperty("nodes").Deserialize<IReadOnlyList<NodeId>>(options)!
                ),
                "RemoveFromGroup" => new GraphCommand.RemoveFromGroup(
                    GroupId.Parse(body.GetProperty("group").GetString() ?? string.Empty),
                    body.GetProperty("nodes").Deserialize<IReadOnlyList<NodeId>>(options)!
                ),
                "SetGroupBounds" => new GraphCommand.SetGroupBounds(
                    GroupId.Parse(body.GetProperty("group").GetString() ?? string.Empty),
                    body.GetProperty("bounds").Deserialize<Rect>(options)
                ),
                "CreateNote" => new GraphCommand.CreateNote(body.GetProperty("note").Deserialize<GraphNote>(options)!),
                "EditNote" => new GraphCommand.EditNote(
                    NoteId.Parse(body.GetProperty("note").GetString() ?? string.Empty),
                    ReadNullableString(body, "title"),
                    body.GetProperty("text").GetString() ?? string.Empty
                ),
                "MoveNote" => new GraphCommand.MoveNote(
                    NoteId.Parse(body.GetProperty("note").GetString() ?? string.Empty),
                    body.GetProperty("position").Deserialize<Vector2>(options)
                ),
                "ResizeNote" => new GraphCommand.ResizeNote(
                    NoteId.Parse(body.GetProperty("note").GetString() ?? string.Empty),
                    body.GetProperty("size").Deserialize<Vector2>(options)
                ),
                "PasteFragment" => new GraphCommand.PasteFragment(
                    body.GetProperty("fragment").Deserialize<GraphFragment>(options)!,
                    body.GetProperty("offset").Deserialize<Vector2>(options),
                    ReadNullable<NodeId>(body, "parent", options)
                ),
                _ => throw new JsonException($"Unknown GraphCommand variant '{variant}'."),
            };
        }

        public override void Write(Utf8JsonWriter writer, GraphCommand value, JsonSerializerOptions options)
        {
            writer.WriteStartObject();
            switch (value)
            {
                case GraphCommand.CreateNode cmd:
                    WriteVariant(writer, "CreateNode", w => WriteProp(w, "node", cmd.Node, options));
                    break;
                case GraphCommand.DeleteElements cmd:
                    WriteVariant(writer, "DeleteElements", w => WriteProp(w, "elements", cmd.Elements, options));
                    break;
                case GraphCommand.MoveNodes cmd:
                    WriteVariant(writer, "MoveNodes", w => WriteProp(w, "positions", cmd.Positions, options));
                    break;
                case GraphCommand.ResizeNode cmd:
                    WriteVariant(writer, "ResizeNode", w =>
                    {
                        w.WriteString("node", cmd.Node.ToString());
                        WriteNullableProp(w, "size", cmd.Size, options);
                    });
                    break;
                case GraphCommand.SetNodeProperty cmd:
                    WriteVariant(writer, "SetNodeProperty", w =>
                    {
                        w.WriteString("node", cmd.Node.ToString());
                        w.WriteString("property", cmd.Property);
                        WriteNullableRefProp(w, "value", cmd.Value, options);
                    });
                    break;
                case GraphCommand.SetNodeParent cmd:
                    WriteVariant(writer, "SetNodeParent", w =>
                    {
                        w.WriteString("node", cmd.Node.ToString());
                        WriteNullableProp(w, "parent", cmd.Parent, options);
                        WriteNullableProp(w, "order", cmd.Order, options);
                    });
                    break;
                case GraphCommand.ReorderChildren cmd:
                    WriteVariant(writer, "ReorderChildren", w =>
                    {
                        w.WriteString("parent", cmd.Parent.ToString());
                        WriteProp(w, "children", cmd.Children, options);
                    });
                    break;
                case GraphCommand.CreatePort cmd:
                    WriteVariant(writer, "CreatePort", w =>
                    {
                        w.WriteString("node", cmd.Node.ToString());
                        WriteProp(w, "port", cmd.Port, options);
                    });
                    break;
                case GraphCommand.RemovePort cmd:
                    WriteVariant(writer, "RemovePort", w =>
                    {
                        w.WriteString("node", cmd.Node.ToString());
                        w.WriteString("port", cmd.Port.ToString());
                    });
                    break;
                case GraphCommand.ReorderPort cmd:
                    WriteVariant(writer, "ReorderPort", w =>
                    {
                        w.WriteString("node", cmd.Node.ToString());
                        w.WriteString("port", cmd.Port.ToString());
                        w.WriteNumber("order", cmd.Order);
                    });
                    break;
                case GraphCommand.SetPortDefault cmd:
                    WriteVariant(writer, "SetPortDefault", w =>
                    {
                        w.WriteString("node", cmd.Node.ToString());
                        w.WriteString("port", cmd.Port.ToString());
                        WriteNullableRefProp(w, "value", cmd.Value, options);
                    });
                    break;
                case GraphCommand.Connect cmd:
                    WriteVariant(writer, "Connect", w => WriteProp(w, "edge", cmd.Edge, options));
                    break;
                case GraphCommand.ReplaceConnection cmd:
                    WriteVariant(writer, "ReplaceConnection", w => WriteProp(w, "edge", cmd.Edge, options));
                    break;
                case GraphCommand.Disconnect cmd:
                    WriteVariant(writer, "Disconnect", w => w.WriteString("edge", cmd.Edge.ToString()));
                    break;
                case GraphCommand.SetEdgeProperty cmd:
                    WriteVariant(writer, "SetEdgeProperty", w =>
                    {
                        w.WriteString("edge", cmd.Edge.ToString());
                        w.WriteString("property", cmd.Property);
                        WriteNullableRefProp(w, "value", cmd.Value, options);
                    });
                    break;
                case GraphCommand.CreateVariable cmd:
                    WriteVariant(writer, "CreateVariable", w => WriteProp(w, "variable", cmd.Variable, options));
                    break;
                case GraphCommand.RenameVariable cmd:
                    WriteVariant(writer, "RenameVariable", w =>
                    {
                        w.WriteString("variable", cmd.Variable.ToString());
                        w.WriteString("name", cmd.Name);
                    });
                    break;
                case GraphCommand.SetVariableDefault cmd:
                    WriteVariant(writer, "SetVariableDefault", w =>
                    {
                        w.WriteString("variable", cmd.Variable.ToString());
                        WriteNullableRefProp(w, "value", cmd.Value, options);
                    });
                    break;
                case GraphCommand.DeleteVariable cmd:
                    WriteVariant(writer, "DeleteVariable", w => w.WriteString("variable", cmd.Variable.ToString()));
                    break;
                case GraphCommand.SetGraphSetting cmd:
                    WriteVariant(writer, "SetGraphSetting", w =>
                    {
                        w.WriteString("setting", cmd.Setting);
                        WriteNullableRefProp(w, "value", cmd.Value, options);
                    });
                    break;
                case GraphCommand.CreateGroup cmd:
                    WriteVariant(writer, "CreateGroup", w => WriteProp(w, "group", cmd.Group, options));
                    break;
                case GraphCommand.MoveIntoGroup cmd:
                    WriteVariant(writer, "MoveIntoGroup", w =>
                    {
                        w.WriteString("group", cmd.Group.ToString());
                        WriteProp(w, "nodes", cmd.Nodes, options);
                    });
                    break;
                case GraphCommand.RemoveFromGroup cmd:
                    WriteVariant(writer, "RemoveFromGroup", w =>
                    {
                        w.WriteString("group", cmd.Group.ToString());
                        WriteProp(w, "nodes", cmd.Nodes, options);
                    });
                    break;
                case GraphCommand.SetGroupBounds cmd:
                    WriteVariant(writer, "SetGroupBounds", w =>
                    {
                        w.WriteString("group", cmd.Group.ToString());
                        WriteProp(w, "bounds", cmd.Bounds, options);
                    });
                    break;
                case GraphCommand.CreateNote cmd:
                    WriteVariant(writer, "CreateNote", w => WriteProp(w, "note", cmd.Note, options));
                    break;
                case GraphCommand.EditNote cmd:
                    WriteVariant(writer, "EditNote", w =>
                    {
                        w.WriteString("note", cmd.Note.ToString());
                        if (cmd.Title is null)
                        {
                            w.WriteNull("title");
                        }
                        else
                        {
                            w.WriteString("title", cmd.Title);
                        }

                        w.WriteString("text", cmd.Text);
                    });
                    break;
                case GraphCommand.MoveNote cmd:
                    WriteVariant(writer, "MoveNote", w =>
                    {
                        w.WriteString("note", cmd.Note.ToString());
                        WriteProp(w, "position", cmd.Position, options);
                    });
                    break;
                case GraphCommand.ResizeNote cmd:
                    WriteVariant(writer, "ResizeNote", w =>
                    {
                        w.WriteString("note", cmd.Note.ToString());
                        WriteProp(w, "size", cmd.Size, options);
                    });
                    break;
                case GraphCommand.PasteFragment cmd:
                    WriteVariant(writer, "PasteFragment", w =>
                    {
                        WriteProp(w, "fragment", cmd.Fragment, options);
                        WriteProp(w, "offset", cmd.Offset, options);
                        WriteNullableProp(w, "parent", cmd.Parent, options);
                    });
                    break;
                default:
                    throw new JsonException($"Unsupported GraphCommand '{value.GetType().Name}'.");
            }

            writer.WriteEndObject();
        }

        private static void WriteVariant(Utf8JsonWriter writer, string name, Action<Utf8JsonWriter> writeFields)
        {
            writer.WritePropertyName(name);
            writer.WriteStartObject();
            writeFields(writer);
            writer.WriteEndObject();
        }

        private static void WriteProp<T>(Utf8JsonWriter writer, string name, T value, JsonSerializerOptions options)
        {
            writer.WritePropertyName(name);
            JsonSerializer.Serialize(writer, value, options);
        }

        private static void WriteNullableProp<T>(
            Utf8JsonWriter writer,
            string name,
            T? value,
            JsonSerializerOptions options
        )
            where T : struct
        {
            if (value is { } present)
            {
                WriteProp(writer, name, present, options);
            }
            else
            {
                writer.WriteNull(name);
            }
        }

        private static void WriteNullableRefProp<T>(
            Utf8JsonWriter writer,
            string name,
            T? value,
            JsonSerializerOptions options
        )
            where T : class
        {
            if (value is not null)
            {
                WriteProp(writer, name, value, options);
            }
            else
            {
                writer.WriteNull(name);
            }
        }

        private static T? ReadNullable<T>(JsonElement obj, string name, JsonSerializerOptions options)
            where T : struct =>
            obj.TryGetProperty(name, out var prop) && prop.ValueKind != JsonValueKind.Null
                ? prop.Deserialize<T>(options)
                : null;

        private static T? ReadNullableRef<T>(JsonElement obj, string name, JsonSerializerOptions options)
            where T : class =>
            obj.TryGetProperty(name, out var prop) && prop.ValueKind != JsonValueKind.Null
                ? prop.Deserialize<T>(options)
                : null;

        private static string? ReadNullableString(JsonElement obj, string name) =>
            obj.TryGetProperty(name, out var prop) && prop.ValueKind != JsonValueKind.Null ? prop.GetString() : null;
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
            diagnostics.Extend(list);
            return diagnostics;
        }

        public override void Write(Utf8JsonWriter writer, GraphDiagnostics value, JsonSerializerOptions options) =>
            JsonSerializer.Serialize(writer, value.AsSlice(), options);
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
            (GraphId, NodeId)? revealNode = null;
            if (root.TryGetProperty("reveal_node", out var revealProp) && revealProp.ValueKind == JsonValueKind.Array)
            {
                revealNode = (
                    GraphId.Parse(revealProp[0].GetString() ?? string.Empty),
                    NodeId.Parse(revealProp[1].GetString() ?? string.Empty)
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
                Target = ReadNullableGuid(root, "target"),
                PinnedTarget = ReadNullableGuid(root, "pinned_target", "pinnedTarget"),
                Stale = root.TryGetProperty("stale", out var stale) && stale.GetBoolean(),
                RunningRevision = ReadNullableU64(root, "running_revision", "runningRevision"),
                AuthoredRevision = ReadNullableU64(root, "authored_revision", "authoredRevision"),
                Nodes =
                    root.TryGetProperty("nodes", out var nodes) && nodes.ValueKind == JsonValueKind.Object
                        ? nodes.Deserialize<Dictionary<NodeId, GraphNodeLiveState>>(options)
                            ?? new Dictionary<NodeId, GraphNodeLiveState>()
                        : new Dictionary<NodeId, GraphNodeLiveState>(),
                Edges =
                    root.TryGetProperty("edges", out var edges) && edges.ValueKind == JsonValueKind.Object
                        ? edges.Deserialize<Dictionary<EdgeId, GraphEdgeLiveState>>(options)
                            ?? new Dictionary<EdgeId, GraphEdgeLiveState>()
                        : new Dictionary<EdgeId, GraphEdgeLiveState>(),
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
            WriteNullableGuid(writer, "target", value.Target);
            WriteNullableGuid(writer, "pinned_target", value.PinnedTarget);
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

        private static Guid? ReadNullableGuid(JsonElement root, params string[] names)
        {
            foreach (var name in names)
            {
                if (root.TryGetProperty(name, out var prop) && prop.ValueKind == JsonValueKind.String)
                {
                    return Guid.Parse(prop.GetString() ?? string.Empty);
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

        private static void WriteNullableGuid(Utf8JsonWriter writer, string name, Guid? value)
        {
            if (value is { } guid)
            {
                writer.WriteString(name, guid.ToString("D"));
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
