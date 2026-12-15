using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Launcher;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor;

internal sealed class EditorHostWireValueJsonConverter : JsonConverter<EditorHostWireValue>
{
    public override bool HandleNull => true;

    public override EditorHostWireValue Read(
        ref Utf8JsonReader reader,
        Type typeToConvert,
        JsonSerializerOptions options
    )
    {
        return reader.TokenType switch
        {
            JsonTokenType.Null => EditorHostWireValue.Null(),
            JsonTokenType.True => EditorHostWireValue.Bool(true),
            JsonTokenType.False => EditorHostWireValue.Bool(false),
            JsonTokenType.Number => ReadNumber(ref reader),
            JsonTokenType.String => EditorHostWireValue.String(reader.GetString() ?? string.Empty),
            JsonTokenType.StartArray => EditorHostWireValue.List(
                JsonSerializer.Deserialize<List<EditorHostWireValue>>(ref reader, options)
                    ?? throw new JsonException("Expected editor host list value.")
            ),
            JsonTokenType.StartObject => EditorHostWireValue.Object(
                JsonSerializer.Deserialize<Dictionary<string, EditorHostWireValue>>(ref reader, options)
                    ?? throw new JsonException("Expected editor host object value.")
            ),
            _ => throw new JsonException($"Unsupported editor host JSON token '{reader.TokenType}'."),
        };
    }

    private static EditorHostWireValue ReadNumber(ref Utf8JsonReader reader)
    {
        if (reader.TryGetInt64(out var signed))
        {
            return EditorHostWireValue.I64(signed);
        }

        if (reader.TryGetUInt64(out var unsigned))
        {
            return EditorHostWireValue.U64(unsigned);
        }

        return EditorHostWireValue.F64(reader.GetDouble());
    }

    public override void Write(Utf8JsonWriter writer, EditorHostWireValue value, JsonSerializerOptions options)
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
                writer.WriteNumberValue((double)value.Value!);
                break;
            case EditorHostWireValueKind.String:
                writer.WriteStringValue(value.AsString());
                break;
            case EditorHostWireValueKind.List:
                JsonSerializer.Serialize(writer, value.AsList(), options);
                break;
            case EditorHostWireValueKind.Object:
                JsonSerializer.Serialize(writer, value.AsObject(), options);
                break;
            default:
                throw new JsonException($"Unsupported editor host value kind '{value.Kind}'.");
        }
    }
}
