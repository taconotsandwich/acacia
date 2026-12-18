using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed class AudioInspectionVoiceIdConverter : JsonConverter<AudioVoiceId>
{
    public override AudioVoiceId Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) =>
        AudioVoiceId.FromNative(reader.GetUInt32());

    public override void Write(Utf8JsonWriter writer, AudioVoiceId value, JsonSerializerOptions options) =>
        writer.WriteNumberValue(value.NativeValue);
}
