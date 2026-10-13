using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Engine;

/// <summary>One line of the timing sidecar. Frame timestamps retain the input clock's estimated alignment.</summary>
[JsonPolymorphic(TypeDiscriminatorPropertyName = "event")]
[JsonDerivedType(typeof(AudioFileRecordingEvent.Header), "header")]
[JsonDerivedType(typeof(AudioFileRecordingEvent.Frames), "frames")]
[JsonDerivedType(typeof(AudioFileRecordingEvent.Finished), "finished")]
public abstract record AudioFileRecordingEvent
{
    public sealed record Header(AudioPcmFormat Format, ulong MaxFrames) : AudioFileRecordingEvent;
    public sealed record Frames(ulong FileFrame, AudioPcmRead Read) : AudioFileRecordingEvent;
    public sealed record Finished(AudioFileRecordingStatus Status) : AudioFileRecordingEvent;

    private static readonly AudioFileRecordingJsonContext Context = new(new JsonSerializerOptions {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        RespectRequiredConstructorParameters = true,
        RespectNullableAnnotations = true,
        Converters = { new JsonStringEnumConverter<AudioTimestampSource>(null, false) },
    });

    /// <summary>Parse one complete JSON line. A truncated line after a crash is not a saved span.</summary>
    public static AudioFileRecordingEvent Parse(string line) =>
        JsonSerializer.Deserialize(line, Context.AudioFileRecordingEvent)
            ?? throw new JsonException("Missing file recording event.");
}

[JsonSerializable(typeof(AudioFileRecordingEvent))]
internal partial class AudioFileRecordingJsonContext : JsonSerializerContext;
