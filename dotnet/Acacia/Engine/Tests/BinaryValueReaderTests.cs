using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public class BinaryValueReaderTests
{
    private const byte TagString = 0;
    private const byte TagInteger = 1;
    private const byte TagFloat = 2;
    private const byte TagBoolean = 3;
    private const byte TagDatetime = 4;
    private const byte TagArray = 5;
    private const byte TagTable = 6;

    [Fact]
    public void StartsWithMagic_DistinguishesBinaryFromText()
    {
        byte[] binary = Aval.Document(a => a.Table(("type", v => v.Str("T"))));
        Assert.True(BinaryValueReader.StartsWithMagic(binary));

        Assert.False(BinaryValueReader.StartsWithMagic(Encoding.UTF8.GetBytes("type = \"T\"\n")));
        Assert.False(BinaryValueReader.StartsWithMagic("AV"u8));
        Assert.False(BinaryValueReader.StartsWithMagic(ReadOnlySpan<byte>.Empty));
    }

    [Fact]
    public void Parse_BinaryMatchesEquivalentToml()
    {
        // The core C4' claim: a baked binary asset decodes to exactly what its TOML source would,
        // so both formats flow through the managed data loader identically.
        var toml =
            "type = \"WeaponStats\"\n"
            + "Damage = 25.5\n"
            + "Ammo = 30\n"
            + "Automatic = true\n"
            + "Tags = [\"ap\", \"he\"]\n"
            + "[atlas]\n"
            + "columns = 4\n"
            + "rows = 8";

        byte[] binary = Aval.Document(a =>
            a.Table(
                ("type", v => v.Str("WeaponStats")),
                ("Damage", v => v.Real(25.5)),
                ("Ammo", v => v.Int(30)),
                ("Automatic", v => v.Bool(true)),
                ("Tags", v => v.Array(x => x.Str("ap"), x => x.Str("he"))),
                ("atlas", v => v.Table(("columns", c => c.Int(4)), ("rows", r => r.Int(8))))
            )
        );

        var tomlFields = TestDataPayload.ParseToml(toml);
        string tomlType = Assert.IsType<string>(tomlFields["type"]);
        tomlFields.Remove("type");
        var (binaryType, binaryFields) = BinaryValueReader.Parse(binary);

        Assert.Equal("WeaponStats", binaryType);
        Assert.Equal(tomlType, binaryType);
        AssertTreeEqual(tomlFields, binaryFields);
    }

    [Fact]
    public void Parse_StripsRootTypeEnvelopeFromFields()
    {
        byte[] binary = Aval.Document(a => a.Table(("type", v => v.Str("MobStatsData")), ("hp", v => v.Int(25))));

        var (typeName, fields) = BinaryValueReader.Parse(binary);

        Assert.Equal("MobStatsData", typeName);
        Assert.False(fields.ContainsKey("type"));
        Assert.Equal(25L, Assert.IsType<long>(fields["hp"]));
    }

    [Fact]
    public void Parse_RootTypeIsEnvelope_NestedTypeKeyStaysInTable()
    {
        // Only the root `type` is the asset-type envelope; a `type` key inside a nested table is
        // ordinary data and must survive.
        byte[] binary = Aval.Document(a =>
            a.Table(
                ("type", v => v.Str("acacia.input.inputactionmap")),
                ("Move", v => v.Table(("type", t => t.Str("Vector2")), ("scale", s => s.Real(2.0))))
            )
        );

        var (typeName, fields) = BinaryValueReader.Parse(binary);

        Assert.Equal("acacia.input.inputactionmap", typeName);
        var move = Assert.IsType<Dictionary<string, object>>(fields["Move"]);
        Assert.Equal("Vector2", move["type"]);
        Assert.Equal(2.0, Assert.IsType<double>(move["scale"]));
    }

    [Fact]
    public void Parse_ScalarValueTypesBoxLikeToml()
    {
        byte[] binary = Aval.Document(a =>
            a.Table(
                ("type", v => v.Str("T")),
                ("i", v => v.Int(-7)),
                ("f", v => v.Real(1.5)),
                ("b", v => v.Bool(false)),
                ("s", v => v.Str("hi"))
            )
        );

        var (_, fields) = BinaryValueReader.Parse(binary);

        Assert.Equal(-7L, Assert.IsType<long>(fields["i"]));
        Assert.Equal(1.5, Assert.IsType<double>(fields["f"]));
        Assert.False(Assert.IsType<bool>(fields["b"]));
        Assert.Equal("hi", Assert.IsType<string>(fields["s"]));
    }

    [Fact]
    public void Parse_UnicodeStringRoundTrips()
    {
        byte[] binary = Aval.Document(a =>
            a.Table(("type", v => v.Str("T")), ("label", v => v.Str("héllo · 世界 · café")))
        );

        var (_, fields) = BinaryValueReader.Parse(binary);
        Assert.Equal("héllo · 世界 · café", fields["label"]);
    }

    [Fact]
    public void Parse_MissingType_Throws()
    {
        byte[] binary = Aval.Document(a => a.Table(("hp", v => v.Int(1))));
        Assert.Throws<FormatException>(() => BinaryValueReader.Parse(binary));
    }

    [Fact]
    public void Parse_NonStringType_Throws()
    {
        byte[] binary = Aval.Document(a => a.Table(("type", v => v.Int(1))));
        Assert.Throws<FormatException>(() => BinaryValueReader.Parse(binary));
    }

    [Fact]
    public void Parse_NonTableRoot_Throws()
    {
        byte[] binary = Aval.Document(a => a.Int(1));
        Assert.Throws<FormatException>(() => BinaryValueReader.Parse(binary));
    }

    [Fact]
    public void Parse_BadMagic_Throws()
    {
        byte[] binary = Aval.Document(a => a.Table(("type", v => v.Str("T"))));
        binary[0] = (byte)'X';
        Assert.Throws<FormatException>(() => BinaryValueReader.Parse(binary));
    }

    [Fact]
    public void Parse_ShortMagic_Throws()
    {
        Assert.Throws<FormatException>(() => BinaryValueReader.Parse("AV"u8.ToArray()));
    }

    [Fact]
    public void Parse_UnsupportedVersion_Throws()
    {
        byte[] binary = Aval.Document(a => a.Table(("type", v => v.Str("T"))));
        // The u16 version sits directly after the 4-byte magic.
        const ushort unsupported = BinaryValueReader.Format + 1;
        BinaryPrimitives.WriteUInt16LittleEndian(binary.AsSpan(4, 2), unsupported);
        var error = Assert.Throws<FormatException>(() => BinaryValueReader.Parse(binary));
        Assert.Equal(
            $"Binary value: unsupported version {unsupported}; expected {BinaryValueReader.Format}.",
            error.Message
        );
    }

    [Fact]
    public void Parse_UnknownTag_Throws()
    {
        byte[] payload = Header().Concat(new byte[] { 99 }).ToArray();
        Assert.Throws<FormatException>(() => BinaryValueReader.Parse(payload));
    }

    [Fact]
    public void Parse_TruncatedValue_Throws()
    {
        // A table header claiming one entry but carrying no key/value bytes.
        byte[] payload = Header().Concat(new byte[] { TagTable }).Concat(U32(1)).ToArray();
        Assert.Throws<FormatException>(() => BinaryValueReader.Parse(payload));
    }

    [Fact]
    public void Parse_TrailingBytes_Throws()
    {
        byte[] binary = Aval.Document(a => a.Table(("type", v => v.Str("T"))));
        byte[] payload = binary.Concat(new byte[] { 0 }).ToArray();
        Assert.Throws<FormatException>(() => BinaryValueReader.Parse(payload));
    }

    [Fact]
    public void Parse_InvalidBooleanByte_Throws()
    {
        // A boolean payload byte outside {0, 1} is rejected, matching the codec's strict read_bool.
        byte[] payload = Header()
            .Concat(new byte[] { TagTable })
            .Concat(U32(2))
            .Concat(Str32("type"))
            .Concat(new byte[] { TagString })
            .Concat(Str32("T"))
            .Concat(Str32("flag"))
            .Concat(new byte[] { TagBoolean, 2 })
            .ToArray();
        Assert.Throws<FormatException>(() => BinaryValueReader.Parse(payload));
    }

    [Fact]
    public void Parse_AStringTableReferenceIsAnError()
    {
        // A packed scene entry may store a string as an index into its string table, with the
        // top bit of the length word set; a value tree has no string table.
        byte[] payload = Header()
            .Concat(new byte[] { TagTable })
            .Concat(U32(1))
            .Concat(Str32("type"))
            .Concat(new byte[] { TagString })
            .Concat(U32(0x8000_0003))
            .ToArray();

        var error = Assert.Throws<FormatException>(() => BinaryValueReader.Parse(payload));

        Assert.Equal(
            $"Binary value: byte {payload.Length - 4}: string table references are only valid inside packed scene "
                + "entries.",
            error.Message
        );
    }

    [Fact]
    public void Parse_DatetimeTagReadsItsTextAsRustEncodesIt()
    {
        // Rust stores a datetime as its text; the reader keeps it apart from a string so it
        // writes back under the same tag.
        byte[] payload = Header()
            .Concat(new byte[] { TagTable })
            .Concat(U32(2))
            .Concat(Str32("type"))
            .Concat(new byte[] { TagString })
            .Concat(Str32("T"))
            .Concat(Str32("when"))
            .Concat(new byte[] { TagDatetime })
            .Concat(Str32("1979-05-27"))
            .ToArray();

        var (_, fields) = BinaryValueReader.Parse(payload);

        Assert.Equal(new AvalDatetime("1979-05-27"), fields["when"]);
    }

    // -- Comparison + payload construction helpers -------------------------------------------------

    private static void AssertTreeEqual(object expected, object actual)
    {
        switch (expected)
        {
            case Dictionary<string, object> expectedTable:
                var actualTable = Assert.IsType<Dictionary<string, object>>(actual);
                Assert.Equal(expectedTable.Count, actualTable.Count);
                foreach (var (key, value) in expectedTable)
                {
                    Assert.True(actualTable.TryGetValue(key, out var actualValue), $"missing key '{key}'");
                    AssertTreeEqual(value, actualValue!);
                }
                break;
            case List<object> expectedList:
                var actualList = Assert.IsType<List<object>>(actual);
                Assert.Equal(expectedList.Count, actualList.Count);
                for (int i = 0; i < expectedList.Count; i++)
                    AssertTreeEqual(expectedList[i], actualList[i]);
                break;
            default:
                Assert.Equal(expected, actual);
                break;
        }
    }

    private static byte[] Header()
    {
        var bytes = new byte[6];
        BinaryValueReader.Magic.CopyTo(bytes);
        BinaryPrimitives.WriteUInt16LittleEndian(bytes.AsSpan(4, 2), BinaryValueReader.Format);
        return bytes;
    }

    private static byte[] U32(uint value)
    {
        var bytes = new byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(bytes, value);
        return bytes;
    }

    private static byte[] Str32(string value)
    {
        var body = Encoding.UTF8.GetBytes(value);
        return U32((uint)body.Length).Concat(body).ToArray();
    }

    private sealed class Utf8Order : IComparer<byte[]>
    {
        public static readonly Utf8Order Instance = new();

        public int Compare(byte[]? left, byte[]? right) => left.AsSpan().SequenceCompareTo(right);
    }

    /// <summary>
    /// Minimal writer for the binary <c>AVAL</c> value encoding, mirroring
    /// <c>acacia_binary::binary_value::encode</c> so tests can bake payloads the reader consumes.
    /// </summary>
    private sealed class Aval
    {
        private readonly List<byte> _bytes = new();

        private Aval() { }

        public static byte[] Document(Action<Aval> writeRoot)
        {
            var writer = new Aval();
            writer._bytes.AddRange(Header());
            writeRoot(writer);
            return writer._bytes.ToArray();
        }

        public Aval Str(string value)
        {
            _bytes.Add(TagString);
            _bytes.AddRange(Str32(value));
            return this;
        }

        public Aval Int(long value)
        {
            _bytes.Add(TagInteger);
            var bytes = new byte[8];
            BinaryPrimitives.WriteInt64LittleEndian(bytes, value);
            _bytes.AddRange(bytes);
            return this;
        }

        public Aval Real(double value)
        {
            _bytes.Add(TagFloat);
            var bytes = new byte[8];
            BinaryPrimitives.WriteDoubleLittleEndian(bytes, value);
            _bytes.AddRange(bytes);
            return this;
        }

        public Aval Bool(bool value)
        {
            _bytes.Add(TagBoolean);
            _bytes.Add(value ? (byte)1 : (byte)0);
            return this;
        }

        public Aval Array(params Action<Aval>[] items)
        {
            _bytes.Add(TagArray);
            _bytes.AddRange(U32((uint)items.Length));
            foreach (var item in items)
                item(this);
            return this;
        }

        public Aval Table(params (string key, Action<Aval> value)[] entries)
        {
            _bytes.Add(TagTable);
            _bytes.AddRange(U32((uint)entries.Length));
            // Keys go out in UTF-8 byte order, as every AVAL writer emits them.
            foreach (
                var (key, value) in entries.OrderBy(entry => Encoding.UTF8.GetBytes(entry.key), Utf8Order.Instance)
            )
            {
                _bytes.AddRange(Str32(key));
                value(this);
            }
            return this;
        }
    }
}
