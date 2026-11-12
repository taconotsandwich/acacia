using System.Reflection;
using Acacia.Engine.Persistence;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Cross-checks the C# kind tags against the Rust ones, one case per tag, so a
/// disagreement names the tag. The <c>AVAL</c> cases read the Rust-authored
/// <c>aval/tag_&lt;name&gt;.aval</c> fixtures (<c>{ "v": value }</c>); the
/// persistence field types mirror <c>FieldType</c> in
/// <c>crates/acacia-storage/src/field_codec.rs</c>.
/// </summary>
public partial class SerializationGoldenTests
{
    // Header (6), table tag (1), entry count (4), key length (4), key "v" (1).
    private const int TagOffset = 16;

    private static object? TagValue(string name) => name switch
    {
        "string" => "s",
        "integer" => 7L,
        "float" => 0.5,
        "boolean" => true,
        "array" => Items(1L),
        "table" => Table(("k", false)),
        _ => null,
    };

    private static byte? TagConstant(Type codec, string name)
    {
        string field = "Tag" + char.ToUpperInvariant(name[0]) + name[1..];
        FieldInfo? constant = codec.GetField(field, BindingFlags.NonPublic | BindingFlags.Static);
        return constant is null ? null : (byte)constant.GetRawConstantValue()!;
    }

    [Theory]
    [InlineData("string", 0)]
    [InlineData("integer", 1)]
    [InlineData("float", 2)]
    [InlineData("boolean", 3)]
    [InlineData("datetime", 4)]
    [InlineData("array", 5)]
    [InlineData("table", 6)]
    public void AvalTag_MatchesTheRustTag(string name, int rustTag)
    {
        byte[] fixture = SerializationFixtures.Read($"aval/tag_{name}.aval");

        Assert.True(fixture[TagOffset] == rustTag, $"aval/tag_{name}.aval holds tag {fixture[TagOffset]}, pinned {rustTag}");
        Assert.True(
            TagConstant(typeof(BinaryValueReader), name) == rustTag,
            $"BinaryValueReader.Tag{name} is {TagConstant(typeof(BinaryValueReader), name)}, Rust TAG_{name.ToUpperInvariant()} is {rustTag}");

        if (TagValue(name) is not { } value)
        {
            // Datetime: the reader knows the tag but refuses it, and the writer has no constant for it.
            FormatException refused = Assert.Throws<FormatException>(() => BinaryValueReader.DecodeTable(fixture));
            Assert.Equal("Binary value: datetime fields are not supported in data assets.", refused.Message);
            Assert.Null(TagConstant(typeof(BinaryValueWriter), name));
            return;
        }

        Assert.True(
            TagConstant(typeof(BinaryValueWriter), name) == rustTag,
            $"BinaryValueWriter.Tag{name} is {TagConstant(typeof(BinaryValueWriter), name)}, Rust TAG_{name.ToUpperInvariant()} is {rustTag}");
        Dictionary<string, object> root = Table(("v", value));
        SerializationFixtures.AssertShared($"aval/tag_{name}.aval", BinaryValueWriter.EncodeTable(root));
        AssertValue(root, BinaryValueReader.DecodeTable(fixture), $"tag_{name}");
    }

    [Theory]
    [InlineData("Bool", 0)]
    [InlineData("Int32", 1)]
    [InlineData("Int64", 2)]
    [InlineData("Float32", 3)]
    [InlineData("Float64", 4)]
    [InlineData("String", 5)]
    [InlineData("Enum", 6)]
    [InlineData("Array", 7)]
    [InlineData("Object", 8)]
    public void PersistenceFieldType_MatchesTheRustFieldType(string name, int rustTag)
    {
        var fieldType = Enum.Parse<PersistenceCodec.PersistenceFieldType>(name);
        Assert.True((byte)fieldType == rustTag, $"PersistenceFieldType.{name} is {(byte)fieldType}, Rust FieldType::{name} is {rustTag}");
    }

    [Fact]
    public void PersistenceFieldType_HasNoTagRustLacks()
    {
        Assert.Equal(9, Enum.GetValues<PersistenceCodec.PersistenceFieldType>().Length);
    }
}
