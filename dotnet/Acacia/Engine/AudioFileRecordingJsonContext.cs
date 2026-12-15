using System.Text.Json.Serialization;

namespace Acacia.Engine;

[JsonSerializable(typeof(AudioFileRecordingEvent))]
internal partial class AudioFileRecordingJsonContext : JsonSerializerContext;
