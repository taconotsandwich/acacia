using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Editor.Inspection;

/// <summary>One field a hook set: its path and either inspector text or structured JSON.</summary>
[JsonConverter(typeof(ComponentFieldEditJsonConverter))]
internal sealed record ComponentFieldEdit(string Path, string Value)
{
    public string? StructuredJson { get; init; }

    public static ComponentFieldEdit Structured(string path, string rawJson) =>
        new(path, string.Empty) { StructuredJson = rawJson };

    private sealed class ComponentFieldEditJsonConverter : JsonConverter<ComponentFieldEdit>
    {
        public override ComponentFieldEdit Read(
            ref Utf8JsonReader reader,
            Type typeToConvert,
            JsonSerializerOptions options
        )
        {
            using var document = JsonDocument.ParseValue(ref reader);
            var root = document.RootElement;
            string path = root.GetProperty("path").GetString() ?? string.Empty;
            var value = root.GetProperty("value");
            return value.ValueKind == JsonValueKind.String
                ? new ComponentFieldEdit(path, value.GetString() ?? string.Empty)
                : Structured(path, value.GetRawText());
        }

        public override void Write(
            Utf8JsonWriter writer,
            ComponentFieldEdit value,
            JsonSerializerOptions options
        )
        {
            writer.WriteStartObject();
            writer.WriteString("path", value.Path);
            writer.WritePropertyName("value");
            if (value.StructuredJson is { } raw)
            {
                writer.WriteRawValue(raw);
            }
            else
            {
                writer.WriteStringValue(value.Value);
            }

            writer.WriteEndObject();
        }
    }
}
