using System.Text;
using System.Text.Json;

namespace Acacia.Testing;

public sealed class InputRecording
{
    public float FrameDeltaSecs { get; }
    public float FixedDeltaSecs { get; }
    public ulong DurationFrames { get; }
    public IReadOnlyList<RecordedInput> Commands { get; }

    public InputRecording(float frameDelta, float fixedDelta, ulong durationFrames, IEnumerable<RecordedInput> commands)
    {
        ArgumentNullException.ThrowIfNull(commands);
        FrameDeltaSecs = frameDelta;
        FixedDeltaSecs = fixedDelta;
        DurationFrames = durationFrames;
        Commands = Array.AsReadOnly(
            commands.Select(entry => new RecordedInput(entry.Frame, entry.Command.Clone())).ToArray()
        );
        Validate();
    }

    public string ToJson()
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartObject();
            writer.WriteNumber("frame_delta_secs", FrameDeltaSecs);
            writer.WriteNumber("fixed_delta_secs", FixedDeltaSecs);
            writer.WriteNumber("duration_frames", DurationFrames);
            writer.WriteStartArray("commands");
            foreach (RecordedInput entry in Commands)
            {
                writer.WriteStartObject();
                writer.WriteNumber("frame", entry.Frame);
                writer.WritePropertyName("command");
                entry.Command.WriteTo(writer);
                writer.WriteEndObject();
            }
            writer.WriteEndArray();
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(stream.ToArray());
    }

    public static InputRecording FromJson(string json)
    {
        using JsonDocument document = JsonDocument.Parse(json);
        JsonElement root = document.RootElement;
        RequireFields(root, ["frame_delta_secs", "fixed_delta_secs", "duration_frames", "commands"]);
        var commands = new List<RecordedInput>();
        foreach (JsonElement entry in root.GetProperty("commands").EnumerateArray())
        {
            RequireFields(entry, ["frame", "command"]);
            commands.Add(
                new RecordedInput(entry.GetProperty("frame").GetUInt64(), entry.GetProperty("command").Clone())
            );
        }
        return new InputRecording(
            root.GetProperty("frame_delta_secs").GetSingle(),
            root.GetProperty("fixed_delta_secs").GetSingle(),
            root.GetProperty("duration_frames").GetUInt64(),
            commands
        );
    }

    internal void RequireClock((float FrameDelta, float FixedDelta) clock)
    {
        ValidateClock(clock);
        if (FrameDeltaSecs != clock.FrameDelta || FixedDeltaSecs != clock.FixedDelta)
            throw new InvalidOperationException("Input recording clock does not match the live frame/fixed clock.");
    }

    internal static void ValidateClock((float FrameDelta, float FixedDelta) clock)
    {
        if (
            !float.IsFinite(clock.FrameDelta)
            || clock.FrameDelta <= 0
            || !float.IsFinite(clock.FixedDelta)
            || clock.FixedDelta <= 0
        )
            throw new InvalidOperationException(
                "Input recording requires positive resolved frame/fixed clock deltas in a live engine frame."
            );
    }

    private void Validate()
    {
        ValidateClock((FrameDeltaSecs, FixedDeltaSecs));
        if (DurationFrames == 0)
            throw new ArgumentException("Input recording duration must be positive.");
        ulong previous = 0;
        foreach (RecordedInput entry in Commands)
        {
            if (entry.Frame < previous || entry.Frame >= DurationFrames)
                throw new ArgumentException(
                    "Recorded input offsets must be ordered and precede the final application frame."
                );
            ValidateInput(entry.Command);
            previous = entry.Frame;
        }
    }

    private static void RequireFields(JsonElement value, string[] names)
    {
        var remaining = new HashSet<string>(names, StringComparer.Ordinal);
        foreach (JsonProperty property in value.EnumerateObject())
            if (!remaining.Remove(property.Name))
                throw new ArgumentException("Unknown or duplicate recording field.");
        if (remaining.Count != 0)
            throw new ArgumentException("Missing recording field.");
    }

    private static void ValidateInput(JsonElement command)
    {
        string? operation = command.GetProperty("op").GetString();
        bool valid = operation switch
        {
            "press" or "release" => command.GetProperty("key").GetString() is { Length: > 0 },
            "press_mouse" or "release_mouse" => command.GetProperty("button").GetString() is { Length: > 0 },
            "type_text" => command.GetProperty("text").GetString() is not null,
            "move_pointer" or "scroll" => float.IsFinite(command.GetProperty("x").GetSingle())
                && float.IsFinite(command.GetProperty("y").GetSingle()),
            "set_gamepad_button" => ValidGamepadButton(command),
            "set_gamepad_axis" => ValidGamepadAxis(command),
            "release_all" => true,
            _ => false,
        };
        if (!valid)
            throw new ArgumentException("Recordings contain only valid input commands.");
    }

    private static bool ValidGamepadButton(JsonElement command)
    {
        _ = command.GetProperty("device").GetUInt32();
        _ = command.GetProperty("button").GetUInt32();
        _ = command.GetProperty("pressed").GetBoolean();
        return true;
    }

    private static bool ValidGamepadAxis(JsonElement command)
    {
        _ = command.GetProperty("device").GetUInt32();
        _ = command.GetProperty("axis").GetUInt32();
        float value = command.GetProperty("value").GetSingle();
        return float.IsFinite(value) && value is >= -1 and <= 1;
    }
}
