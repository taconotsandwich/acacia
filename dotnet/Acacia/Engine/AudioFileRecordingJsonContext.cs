using System.Text.Json.Serialization;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

[JsonSerializable(typeof(AudioFileRecordingEvent))]
internal partial class AudioFileRecordingJsonContext : JsonSerializerContext;
