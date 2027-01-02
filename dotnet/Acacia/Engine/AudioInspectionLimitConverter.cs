using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Engine;

/// <summary>Reads a memory limit, which the engine writes as the largest 64-bit number when there is none.</summary>
internal sealed class AudioInspectionLimitConverter : JsonConverter<long>
{
    /// <summary>A native limit in bytes; <see cref="long.MaxValue"/> for none.</summary>
    internal static long FromNative(ulong bytes) => (long)Math.Min(bytes, long.MaxValue);

    public override long Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) =>
        FromNative(reader.GetUInt64());

    public override void Write(Utf8JsonWriter writer, long value, JsonSerializerOptions options) =>
        writer.WriteNumberValue(value);
}
