using System.Text.Json;

namespace Acacia.Testing;

public sealed class TestLogs
{
    private readonly Action<JsonElement> _enqueue;
    internal TestLogs(Action<JsonElement> enqueue) => _enqueue = enqueue;
    public void Expect(string message, uint count = 1) =>
        _enqueue(TestCommandJson.Create("expect_log", ("message", message), ("count", count)));
}

public sealed class TestArtifacts
{
    private readonly Action<JsonElement> _enqueue;
    internal TestArtifacts(Action<JsonElement> enqueue) => _enqueue = enqueue;
    public void AttachText(string name, string text) =>
        _enqueue(TestCommandJson.Create("attach_text", ("name", name), ("text", text)));
    public void AttachFile(string name, string path) =>
        _enqueue(TestCommandJson.Create("attach_file", ("name", name), ("path", path)));
}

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

    internal static void WriteValue(Utf8JsonWriter writer, object? value)
    {
        switch (value)
        {
            case null: writer.WriteNullValue(); break;
            case JsonElement element: element.WriteTo(writer); break;
            case string text: writer.WriteStringValue(text); break;
            case char character: writer.WriteStringValue(character.ToString()); break;
            case Enum enumeration: writer.WriteStringValue(enumeration.ToString()); break;
            case bool boolean: writer.WriteBooleanValue(boolean); break;
            case byte number: writer.WriteNumberValue(number); break;
            case sbyte number: writer.WriteNumberValue(number); break;
            case short number: writer.WriteNumberValue(number); break;
            case ushort number: writer.WriteNumberValue(number); break;
            case int number: writer.WriteNumberValue(number); break;
            case uint number: writer.WriteNumberValue(number); break;
            case long number: writer.WriteNumberValue(number); break;
            case ulong number: writer.WriteNumberValue(number); break;
            case float number: writer.WriteNumberValue(number); break;
            case double number: writer.WriteNumberValue(number); break;
            case decimal number: writer.WriteNumberValue(number); break;
            case System.Collections.IDictionary dictionary:
                writer.WriteStartObject();
                foreach (System.Collections.DictionaryEntry item in dictionary)
                {
                    if (item.Key is not string key)
                        throw new ArgumentException("Structured test values require string dictionary keys.");
                    writer.WritePropertyName(key);
                    WriteValue(writer, item.Value);
                }
                writer.WriteEndObject();
                break;
            case System.Collections.IEnumerable sequence:
                writer.WriteStartArray();
                foreach (object? item in sequence)
                    WriteValue(writer, item);
                writer.WriteEndArray();
                break;
            default: throw new ArgumentException("Use an overload accepting generated JsonTypeInfo for custom structured test values.");
        }
    }
}
