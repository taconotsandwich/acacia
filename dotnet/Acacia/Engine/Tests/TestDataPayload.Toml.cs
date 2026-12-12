using Acacia.Engine.Serialization;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

/// Payloads written as TOML, read with the timeline package's TOML reader.
internal static partial class TestDataPayload
{
    internal static Dictionary<string, object> ParseToml(string source) =>
        TimelineTomlText.Parse(source)!;

    internal static byte[] Encode(string source) =>
        BinaryValueWriter.EncodeTable(ParseToml(source));
}
