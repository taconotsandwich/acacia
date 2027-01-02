using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed class AudioInspectionVcaIdConverter : JsonConverter<AudioVcaId>
{
    public override AudioVcaId Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) =>
        new(reader.GetUInt32());

    public override void Write(Utf8JsonWriter writer, AudioVcaId value, JsonSerializerOptions options) =>
        writer.WriteNumberValue(value.Value);
}
