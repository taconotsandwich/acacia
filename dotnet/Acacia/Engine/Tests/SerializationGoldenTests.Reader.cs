using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.Input;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The damaged-input rules of the <c>AVAL</c> reader, pinned as C#-authored
/// fixtures the Rust reader checks too: nesting is capped at 64 levels (the
/// root table is level 0), and table keys must be strictly increasing in UTF-8
/// byte order, which also rules out duplicates.
/// </summary>
public partial class SerializationGoldenTests
{
    /// <summary><c>{ "v": [[...[]...]] }</c> with <paramref name="arrays"/> nested arrays.</summary>
    private static Dictionary<string, object> NestedArrays(int arrays)
    {
        object value = Items();
        for (int i = 1; i < arrays; i++)
            value = Items(value);
        return Table(("v", value));
    }

    [Fact]
    public void Aval_ReaderAcceptsTheDeepestAllowedNesting()
    {
        Dictionary<string, object> value = NestedArrays(64);

        byte[] fixture = SerializationFixtures.AssertBytes("aval/depth_64.aval", BinaryValueWriter.EncodeTable(value));

        AssertValue(value, BinaryValueReader.DecodeTable(fixture), "$");
    }

    /// <summary>The writer holds the reader's limit, so the over-deep fixture is built from raw bytes.</summary>
    [Fact]
    public void Aval_WriterRejectsNestingPastTheLimit()
    {
        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            BinaryValueWriter.EncodeTable(NestedArrays(65))
        );

        Assert.Equal("Binary value nesting exceeds the 64 level limit.", error.Message);
    }

    [Fact]
    public void Aval_ReaderRejectsNestingPastTheLimit()
    {
        byte[] fixture = SerializationFixtures.AssertBytes("aval/depth_65.invalid.aval", RawNestedArrays(65));

        FormatException error = Assert.Throws<FormatException>(() => BinaryValueReader.DecodeTable(fixture));
        // Header (6), table (5), key "v" (5), then 64 arrays of 5 bytes: the 65th array's tag.
        Assert.Equal("Binary value: byte 336: value nesting exceeds the 64 level limit.", error.Message);
    }

    [Fact]
    public void Aval_ReaderRejectsADuplicateKey()
    {
        byte[] fixture = SerializationFixtures.AssertBytes(
            "aval/key_duplicate.invalid.aval",
            RawTable(("a", 1L), ("a", 2L))
        );

        FormatException error = Assert.Throws<FormatException>(() => BinaryValueReader.DecodeTable(fixture));
        Assert.Equal("Binary value: byte 25: table key 'a' is a duplicate or not in UTF-8 order.", error.Message);
    }

    /// <summary>
    /// <c>\U0001D11E</c> before <c>Ａ</c> is UTF-16 code-unit order, not UTF-8
    /// byte order, so a writer that sorts by <see cref="string.CompareOrdinal(string, string)"/> is caught.
    /// </summary>
    [Fact]
    public void Aval_ReaderRejectsKeysOutOfUtf8Order()
    {
        byte[] fixture = SerializationFixtures.AssertBytes(
            "aval/key_unsorted.invalid.aval",
            RawTable(("\U0001D11E", 2L), ("Ａ", 1L))
        );

        FormatException error = Assert.Throws<FormatException>(() => BinaryValueReader.DecodeTable(fixture));
        Assert.Equal("Binary value: byte 28: table key 'Ａ' is a duplicate or not in UTF-8 order.", error.Message);
    }

    /// <summary>
    /// The Rust writer pins one entry per TOML datetime form; C# keeps each as its text and
    /// writes the same bytes back.
    /// </summary>
    [Fact]
    public void Aval_ReaderKeepsEveryRustDatetimeForm()
    {
        Dictionary<string, object> value = Table(
            ("date", new AvalDatetime("1979-05-27")),
            ("local", new AvalDatetime("1979-05-27T07:32:00")),
            ("offset", new AvalDatetime("1979-05-27T07:32:00Z")),
            ("offset_fraction", new AvalDatetime("1979-05-27T00:32:00.999999-07:00")),
            ("time", new AvalDatetime("07:32:00"))
        );

        byte[] fixture = SerializationFixtures.AssertShared(
            "aval/datetime.rust.aval",
            BinaryValueWriter.EncodeTable(value)
        );

        AssertValue(value, BinaryValueReader.DecodeTable(fixture), "$");
    }

    /// <summary>The bytes of <see cref="NestedArrays"/>, written without the writer's depth limit.</summary>
    private static byte[] RawNestedArrays(int arrays)
    {
        var bytes = new List<byte>();
        bytes.AddRange(TableHeader());
        AddU32(bytes, 1);
        AddU32(bytes, 1);
        bytes.Add((byte)'v');
        for (int i = 1; i <= arrays; i++)
        {
            bytes.Add(BinaryValueReader.TagArray);
            AddU32(bytes, i < arrays ? 1u : 0u);
        }

        return bytes.ToArray();
    }

    /// <summary>A root table of integers with its entries in the given order, sorted or not.</summary>
    private static byte[] RawTable(params (string Key, long Value)[] entries)
    {
        var bytes = new List<byte>();
        bytes.AddRange(TableHeader());
        AddU32(bytes, (uint)entries.Length);
        foreach ((string key, long value) in entries)
        {
            byte[] keyBytes = Encoding.UTF8.GetBytes(key);
            AddU32(bytes, (uint)keyBytes.Length);
            bytes.AddRange(keyBytes);
            bytes.Add(BinaryValueReader.TagInteger);
            var integer = new byte[8];
            BinaryPrimitives.WriteInt64LittleEndian(integer, value);
            bytes.AddRange(integer);
        }

        return bytes.ToArray();
    }

    private static byte[] TableHeader()
    {
        var header = new byte[7];
        BinaryValueReader.Magic.CopyTo(header);
        BinaryPrimitives.WriteUInt16LittleEndian(header.AsSpan(4, 2), BinaryValueReader.Format);
        header[6] = BinaryValueReader.TagTable;
        return header;
    }

    private static void AddU32(List<byte> bytes, uint value)
    {
        var buffer = new byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(buffer, value);
        bytes.AddRange(buffer);
    }
}
