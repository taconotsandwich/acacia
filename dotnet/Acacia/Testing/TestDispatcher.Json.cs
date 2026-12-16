using System.Text.Json;

namespace Acacia.Testing;

public sealed partial class TestDispatcher
{
    private byte[] WriteDiscovery() =>
        WriteJson(writer =>
        {
            writer.WriteStartObject();
            writer.WriteStartArray("tests");
            foreach (
                TestCaseDefinition definition in _cases.Values.OrderBy(
                    item => item.Descriptor.Id,
                    StringComparer.Ordinal
                )
            )
            {
                TestDescriptor descriptor = definition.Descriptor;
                writer.WriteStartObject();
                writer.WriteString("id", descriptor.Id);
                writer.WriteString("name", descriptor.Name);
                writer.WriteString("language", "csharp");
                WriteSource(writer, descriptor.SourceFile, descriptor.SourceLine);
                WriteOptions(writer, descriptor.Options);
                WriteStrings(writer, "covers", descriptor.Covers);
                writer.WriteStartArray("parameters");
                foreach (object? parameter in descriptor.Parameters)
                    TestCommandJson.WriteValue(writer, parameter, nonFiniteAsNames: true);
                writer.WriteEndArray();
                writer.WriteEndObject();
            }
            writer.WriteEndArray();
            writer.WriteEndObject();
        });

    private byte[] WriteResult() =>
        WriteJson(writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("status", _execution?.Status ?? "canceled");
            if (_execution?.Failures.FirstOrDefault() is { } failure)
            {
                writer.WritePropertyName("failure");
                WriteFailure(writer, failure);
            }
            else
                writer.WriteNull("failure");
            writer.WriteStartArray("failures");
            if (_execution is not null)
                foreach (TestFailureRecord item in _execution.Failures)
                    WriteFailure(writer, item);
            writer.WriteEndArray();
            writer.WriteStartArray("commands");
            if (_context is not null)
                foreach (JsonElement command in _context.DrainCommands())
                    command.WriteTo(writer);
            writer.WriteEndArray();
            writer.WriteStartArray("observations");
            writer.WriteEndArray();
            writer.WriteEndObject();
        });

    private static void WriteFailure(Utf8JsonWriter writer, TestFailureRecord failure)
    {
        writer.WriteStartObject();
        writer.WriteString("kind", failure.Kind);
        writer.WriteString("message", failure.Message);
        writer.WriteString("expected", failure.Expected);
        writer.WriteString("actual", failure.Actual);
        WriteSource(writer, failure.SourceFile, failure.SourceLine);
        writer.WriteNumber("frame", failure.Frame);
        writer.WriteNumber("fixed_tick", failure.FixedTick);
        writer.WriteEndObject();
    }

    private static void WriteOptions(Utf8JsonWriter writer, TestOptions options)
    {
        writer.WriteStartObject("options");
        writer.WriteString("fixture", options.Fixture);
        writer.WriteString("host", options.Host.ToString().ToLowerInvariant());
        writer.WriteString("presentation", options.Presentation.ToString().ToLowerInvariant());
        WriteStrings(writer, "requires", options.Requires);
        WriteStrings(writer, "tags", options.Tags);
        writer.WriteNumber("frame_delta_secs", options.FrameDeltaSecs);
        if (options.FixedDeltaSecs is { } fixedDelta)
            writer.WriteNumber("fixed_delta_secs", fixedDelta);
        else
            writer.WriteNull("fixed_delta_secs");
        writer.WriteNumber("max_frames", options.MaxFrames);
        writer.WriteNumber("timeout_ms", options.TimeoutMilliseconds);
        writer.WriteEndObject();
    }

    private static void WriteSource(Utf8JsonWriter writer, string? file, int line)
    {
        if (string.IsNullOrEmpty(file))
        {
            writer.WriteNull("source");
            return;
        }
        writer.WriteStartObject("source");
        writer.WriteString("file", file);
        writer.WriteNumber("line", line);
        writer.WriteEndObject();
    }

    private static void WriteStrings(Utf8JsonWriter writer, string name, IEnumerable<string> values)
    {
        writer.WriteStartArray(name);
        foreach (string value in values)
            writer.WriteStringValue(value);
        writer.WriteEndArray();
    }

    private static byte[] WriteJson(Action<Utf8JsonWriter> write)
    {
        using var output = new MemoryStream();
        using (var writer = new Utf8JsonWriter(output))
            write(writer);
        return output.ToArray();
    }
}
