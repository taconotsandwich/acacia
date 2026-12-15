using System.Text.Json;

namespace Acacia.Testing;

internal static class TestCommandJson
{
    internal static JsonElement Create(string operation, params (string Name, object? Value)[] fields)
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartObject();
            writer.WriteString("op", operation);
            foreach ((string name, object? value) in fields)
            {
                writer.WritePropertyName(name);
                WriteValue(writer, value);
            }
            writer.WriteEndObject();
        }
        using JsonDocument document = JsonDocument.Parse(stream.ToArray());
        return document.RootElement.Clone();
    }

    /// Writes `value` as JSON. A non-finite float or double throws, so a command
    /// never carries one to the host, unless `nonFiniteAsNames` asks for the
    /// named literals `NaN`, `Infinity` and `-Infinity` (discovery metadata).
    internal static void WriteValue(Utf8JsonWriter writer, object? value, bool nonFiniteAsNames = false)
    {
        switch (value)
        {
            case null:
                writer.WriteNullValue();
                break;
            case JsonElement element:
                element.WriteTo(writer);
                break;
            case string text:
                writer.WriteStringValue(text);
                break;
            case char character:
                writer.WriteStringValue(character.ToString());
                break;
            case Enum enumeration:
                writer.WriteStringValue(enumeration.ToString());
                break;
            case bool boolean:
                writer.WriteBooleanValue(boolean);
                break;
            case byte number:
                writer.WriteNumberValue(number);
                break;
            case sbyte number:
                writer.WriteNumberValue(number);
                break;
            case short number:
                writer.WriteNumberValue(number);
                break;
            case ushort number:
                writer.WriteNumberValue(number);
                break;
            case int number:
                writer.WriteNumberValue(number);
                break;
            case uint number:
                writer.WriteNumberValue(number);
                break;
            case long number:
                writer.WriteNumberValue(number);
                break;
            case ulong number:
                writer.WriteNumberValue(number);
                break;
            case float number when nonFiniteAsNames && !float.IsFinite(number):
                writer.WriteStringValue(NonFiniteName(number));
                break;
            case float number:
                writer.WriteNumberValue(number);
                break;
            case double number when nonFiniteAsNames && !double.IsFinite(number):
                writer.WriteStringValue(NonFiniteName(number));
                break;
            case double number:
                writer.WriteNumberValue(number);
                break;
            case decimal number:
                writer.WriteNumberValue(number);
                break;
            case System.Collections.IDictionary dictionary:
                writer.WriteStartObject();
                foreach (System.Collections.DictionaryEntry item in dictionary)
                {
                    if (item.Key is not string key)
                        throw new ArgumentException("Structured test values require string dictionary keys.");
                    writer.WritePropertyName(key);
                    WriteValue(writer, item.Value, nonFiniteAsNames);
                }
                writer.WriteEndObject();
                break;
            case System.Collections.IEnumerable sequence:
                writer.WriteStartArray();
                foreach (object? item in sequence)
                    WriteValue(writer, item, nonFiniteAsNames);
                writer.WriteEndArray();
                break;
            default:
                throw new ArgumentException(
                    "Use an overload accepting generated JsonTypeInfo for custom structured test values."
                );
        }
    }

    /// JSON has no number for NaN or the infinities, so discovery writes them as the
    /// strings `NaN`, `Infinity` and `-Infinity`, the spelling System.Text.Json
    /// uses for named floating-point literals.
    private static string NonFiniteName(double value) =>
        double.IsNaN(value) ? "NaN"
        : value > 0 ? "Infinity"
        : "-Infinity";
}
