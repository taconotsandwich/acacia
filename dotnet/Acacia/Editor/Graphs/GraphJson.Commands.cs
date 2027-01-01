using System.Numerics;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Graphs;

internal static partial class GraphJson
{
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
                    body.GetProperty("positions").Deserialize<Dictionary<GraphNodeId, Vector2>>(options)!
                ),
                "ResizeNode" => new GraphCommand.ResizeNode(
                    GraphNodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    ReadNullable<Vector2>(body, "size", options)
                ),
                "SetNodeProperty" => new GraphCommand.SetNodeProperty(
                    GraphNodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    body.GetProperty("property").GetString() ?? string.Empty,
                    ReadNullableRef<GraphValue>(body, "value", options)
                ),
                "SetNodeParent" => new GraphCommand.SetNodeParent(
                    GraphNodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    ReadNullable<GraphNodeId>(body, "parent", options),
                    ReadNullable<int>(body, "order", options)
                ),
                "ReorderChildren" => new GraphCommand.ReorderChildren(
                    GraphNodeId.Parse(body.GetProperty("parent").GetString() ?? string.Empty),
                    body.GetProperty("children").Deserialize<IReadOnlyList<GraphNodeId>>(options)!
                ),
                "CreatePort" => new GraphCommand.CreatePort(
                    GraphNodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    body.GetProperty("port").Deserialize<GraphPort>(options)!
                ),
                "RemovePort" => new GraphCommand.RemovePort(
                    GraphNodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    GraphPortId.Parse(body.GetProperty("port").GetString() ?? string.Empty)
                ),
                "ReorderPort" => new GraphCommand.ReorderPort(
                    GraphNodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    GraphPortId.Parse(body.GetProperty("port").GetString() ?? string.Empty),
                    body.GetProperty("order").GetInt32()
                ),
                "SetPortDefault" => new GraphCommand.SetPortDefault(
                    GraphNodeId.Parse(body.GetProperty("node").GetString() ?? string.Empty),
                    GraphPortId.Parse(body.GetProperty("port").GetString() ?? string.Empty),
                    ReadNullableRef<GraphValue>(body, "value", options)
                ),
                "Connect" => new GraphCommand.Connect(body.GetProperty("edge").Deserialize<GraphEdge>(options)!),
                "ReplaceConnection" => new GraphCommand.ReplaceConnection(
                    body.GetProperty("edge").Deserialize<GraphEdge>(options)!
                ),
                "Disconnect" => new GraphCommand.Disconnect(
                    GraphEdgeId.Parse(body.GetProperty("edge").GetString() ?? string.Empty)
                ),
                "SetEdgeProperty" => new GraphCommand.SetEdgeProperty(
                    GraphEdgeId.Parse(body.GetProperty("edge").GetString() ?? string.Empty),
                    body.GetProperty("property").GetString() ?? string.Empty,
                    ReadNullableRef<GraphValue>(body, "value", options)
                ),
                "CreateVariable" => new GraphCommand.CreateVariable(
                    body.GetProperty("variable").Deserialize<GraphVariable>(options)!
                ),
                "RenameVariable" => new GraphCommand.RenameVariable(
                    GraphVariableId.Parse(body.GetProperty("variable").GetString() ?? string.Empty),
                    body.GetProperty("name").GetString() ?? string.Empty
                ),
                "SetVariableDefault" => new GraphCommand.SetVariableDefault(
                    GraphVariableId.Parse(body.GetProperty("variable").GetString() ?? string.Empty),
                    ReadNullableRef<GraphValue>(body, "value", options)
                ),
                "DeleteVariable" => new GraphCommand.DeleteVariable(
                    GraphVariableId.Parse(body.GetProperty("variable").GetString() ?? string.Empty)
                ),
                "SetGraphSetting" => new GraphCommand.SetGraphSetting(
                    body.GetProperty("setting").GetString() ?? string.Empty,
                    ReadNullableRef<GraphValue>(body, "value", options)
                ),
                "CreateGroup" => new GraphCommand.CreateGroup(
                    body.GetProperty("group").Deserialize<GraphGroup>(options)!
                ),
                "MoveIntoGroup" => new GraphCommand.MoveIntoGroup(
                    GraphGroupId.Parse(body.GetProperty("group").GetString() ?? string.Empty),
                    body.GetProperty("nodes").Deserialize<IReadOnlyList<GraphNodeId>>(options)!
                ),
                "RemoveFromGroup" => new GraphCommand.RemoveFromGroup(
                    GraphGroupId.Parse(body.GetProperty("group").GetString() ?? string.Empty),
                    body.GetProperty("nodes").Deserialize<IReadOnlyList<GraphNodeId>>(options)!
                ),
                "SetGroupBounds" => new GraphCommand.SetGroupBounds(
                    GraphGroupId.Parse(body.GetProperty("group").GetString() ?? string.Empty),
                    body.GetProperty("bounds").Deserialize<Rect>(options)
                ),
                "CreateNote" => new GraphCommand.CreateNote(body.GetProperty("note").Deserialize<GraphNote>(options)!),
                "EditNote" => new GraphCommand.EditNote(
                    GraphNoteId.Parse(body.GetProperty("note").GetString() ?? string.Empty),
                    ReadNullableString(body, "title"),
                    body.GetProperty("text").GetString() ?? string.Empty
                ),
                "MoveNote" => new GraphCommand.MoveNote(
                    GraphNoteId.Parse(body.GetProperty("note").GetString() ?? string.Empty),
                    body.GetProperty("position").Deserialize<Vector2>(options)
                ),
                "ResizeNote" => new GraphCommand.ResizeNote(
                    GraphNoteId.Parse(body.GetProperty("note").GetString() ?? string.Empty),
                    body.GetProperty("size").Deserialize<Vector2>(options)
                ),
                "PasteFragment" => new GraphCommand.PasteFragment(
                    body.GetProperty("fragment").Deserialize<GraphFragment>(options)!,
                    body.GetProperty("offset").Deserialize<Vector2>(options),
                    ReadNullable<GraphNodeId>(body, "parent", options)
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
}
