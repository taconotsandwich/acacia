using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

internal static class TestDataPayload
{
    internal static byte[] Encode(string source)
    {
        var (typeName, fields) = TomlReader.Parse(source);
        fields.Add("type", typeName);
        return BinaryValueWriter.EncodeTable(fields);
    }

    internal static Dictionary<string, object> DecodeTable(ReadOnlySpan<byte> payload) =>
        BinaryValueReader.DecodeTable(payload);

    internal static Dictionary<string, object> Table(
        IReadOnlyDictionary<string, object> parent,
        string key) =>
        Assert.IsType<Dictionary<string, object>>(parent[key]);

    internal static List<object> Array(
        IReadOnlyDictionary<string, object> parent,
        string key) =>
        Assert.IsType<List<object>>(parent[key]);

    internal static Dictionary<string, object> Feature(
        IReadOnlyDictionary<string, object> config,
        string id)
    {
        return Array(config, "features")
            .Select(Assert.IsType<Dictionary<string, object>>)
            .Single(feature => Assert.IsType<string>(feature["id"]) == id);
    }
}
