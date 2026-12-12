using System.Text.Json;
using Acacia.Engine;

namespace Acacia.Testing;

public sealed partial class TestInput
{
    public ulong Window { get; set; }
    private readonly Action<JsonElement> _enqueue;
    internal TestInput(Action<JsonElement> enqueue, Func<ulong> frame,
        Func<(float FrameDelta, float FixedDelta)> clock, TestWait wait, Action requireOwningThread)
    {
        _enqueue = enqueue;
        _frame = frame;
        _clock = clock;
        _wait = wait;
        _requireOwningThread = requireOwningThread;
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
    public void Press(Key key) => KeyCommand("press", key);
    public void Release(Key key) => KeyCommand("release", key);
    public void PressMouse(MouseButton button) => MouseCommand("press_mouse", button);
    public void ReleaseMouse(MouseButton button) => MouseCommand("release_mouse", button);

    private void KeyCommand(string operation, Key key)
    {
        if (!Enum.IsDefined(key)) throw new ArgumentOutOfRangeException(nameof(key));
        RecordAndEnqueue(TestCommandJson.Create(operation, ("window", Window), ("key", key.ToString())));
    }

    private void MouseCommand(string operation, MouseButton button)
    {
        string control = button switch
        {
            MouseButton.Left => "LeftButton",
            MouseButton.Right => "RightButton",
            MouseButton.Middle => "MiddleButton",
            MouseButton.Back => "Button4",
            MouseButton.Forward => "Button5",
            _ => throw new ArgumentOutOfRangeException(nameof(button)),
        };
        RecordAndEnqueue(TestCommandJson.Create(operation, ("window", Window), ("button", control)));
    }
#endif
    public void TypeText(string text) => RecordAndEnqueue(TestCommandJson.Create("type_text", ("window", Window), ("text", text)));
    public void MovePointer(float x, float y) => RecordAndEnqueue(TestCommandJson.Create("move_pointer", ("window", Window), ("x", x), ("y", y)));
    public void Scroll(float x, float y) => RecordAndEnqueue(TestCommandJson.Create("scroll", ("window", Window), ("x", x), ("y", y)));
    public void ReleaseAll() => RecordAndEnqueue(TestCommandJson.Create("release_all"));
    public void SetGamepadButton(uint device, uint button, bool pressed) =>
        RecordAndEnqueue(TestCommandJson.Create("set_gamepad_button", ("device", device), ("button", button), ("pressed", pressed)));
    public void SetGamepadAxis(uint device, uint axis, float value)
    {
        if (!float.IsFinite(value) || value < -1 || value > 1)
            throw new ArgumentOutOfRangeException(nameof(value), "Gamepad axes must be between -1 and 1.");
        RecordAndEnqueue(TestCommandJson.Create("set_gamepad_axis", ("device", device), ("axis", axis), ("value", value)));
    }
}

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

    /// Writes `value` as JSON. A non-finite float or double throws, so a command
    /// never carries one to the host, unless `nonFiniteAsNames` asks for the
    /// named literals `NaN`, `Infinity` and `-Infinity` (discovery metadata).
    internal static void WriteValue(Utf8JsonWriter writer, object? value, bool nonFiniteAsNames = false)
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
            case float number when nonFiniteAsNames && !float.IsFinite(number):
                writer.WriteStringValue(NonFiniteName(number));
                break;
            case float number: writer.WriteNumberValue(number); break;
            case double number when nonFiniteAsNames && !double.IsFinite(number):
                writer.WriteStringValue(NonFiniteName(number));
                break;
            case double number: writer.WriteNumberValue(number); break;
            case decimal number: writer.WriteNumberValue(number); break;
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
            default: throw new ArgumentException("Use an overload accepting generated JsonTypeInfo for custom structured test values.");
        }
    }

    /// JSON has no number for NaN or the infinities, so discovery writes them as the
    /// strings `NaN`, `Infinity` and `-Infinity`, the spelling System.Text.Json
    /// uses for named floating-point literals.
    private static string NonFiniteName(double value) =>
        double.IsNaN(value) ? "NaN" : value > 0 ? "Infinity" : "-Infinity";
}
