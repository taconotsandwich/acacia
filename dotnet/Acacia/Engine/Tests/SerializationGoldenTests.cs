using System.Text;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Golden serialization bytes. The <c>AVAL</c> fixtures are authored by the Rust
/// suite (<c>crates/acacia-binary/src/tests/binary_value/golden.rs</c>) and read
/// here, so <see cref="BinaryValueWriter"/> and <see cref="BinaryValueReader"/>
/// must agree with Rust byte for byte; <c>key_order.csharp.aval</c> is authored
/// here because the two writers order table keys differently.
/// </summary>
public partial class SerializationGoldenTests
{
    private static Dictionary<string, object> Table(params (string Key, object Value)[] entries)
    {
        var table = new Dictionary<string, object>(StringComparer.Ordinal);
        foreach ((string key, object value) in entries)
            table.Add(key, value);
        return table;
    }

    private static List<object> Items(params object[] items) => new(items);

    /// <summary>The value <c>golden.aval</c> holds; mirrors <c>golden_value()</c> in Rust.</summary>
    private static Dictionary<string, object> GoldenValue() => Table(
        ("type", "SerializationPin"),
        ("text", "plain"),
        ("unicode", "héllo wörld, 世界, \U0001D11E"),
        ("clé", "non-ASCII key"),
        ("empty_string", ""),
        ("int_zero", 0L),
        ("int_negative", -42L),
        ("int_max", long.MaxValue),
        ("int_min", long.MinValue),
        ("float", 1.5),
        ("float_negative", -2.25),
        ("float_large", 1.0e300),
        ("bool_true", true),
        ("bool_false", false),
        ("array", Items(1L, "two", 3.5, true, Items(10L, 20L), Table(("k", "v")))),
        ("empty_array", Items()),
        ("empty_table", Table()),
        ("nested", Table(
            ("flag", false),
            ("inner", Table(
                ("depth", 2L),
                ("list", Items("a", "b")),
                ("empty", Table()))))));

    [Fact]
    public void Aval_GoldenValueEncodesToTheSharedFixture()
    {
        byte[] fixture = SerializationFixtures.AssertShared(
            "aval/golden.aval", BinaryValueWriter.EncodeTable(GoldenValue()));

        Assert.Equal("AVAL"u8.ToArray(), fixture[..4]);
        Assert.Equal(new byte[] { 1, 0 }, fixture[4..6]);
    }

    [Fact]
    public void Aval_SharedFixtureDecodesToTheGoldenValue()
    {
        AssertValue(GoldenValue(), BinaryValueReader.DecodeTable(SerializationFixtures.Read("aval/golden.aval")), "$");
    }

    [Fact]
    public void Aval_ParseStripsTheTypeEnvelopeFromTheSharedFixture()
    {
        (string typeName, Dictionary<string, object> fields) =
            BinaryValueReader.Parse(SerializationFixtures.Read("aval/golden.aval"));

        Dictionary<string, object> expected = GoldenValue();
        expected.Remove("type");
        Assert.Equal("SerializationPin", typeName);
        AssertValue(expected, fields, "$");
    }

    /// <summary>
    /// The C# writer orders keys by UTF-16 code unit, Rust by UTF-8 byte, so
    /// <c>Ａ</c> and <c>\U0001D11E</c> come out in opposite orders. Both
    /// readers accept either order; the Rust strict-key decoder rejects this one.
    /// </summary>
    [Fact]
    public void Aval_KeyOrderPinsUtf16OrdinalOrder()
    {
        Dictionary<string, object> value = Table(("Ａ", 1L), ("\U0001D11E", 2L));

        byte[] fixture = SerializationFixtures.AssertBytes(
            "aval/key_order.csharp.aval", BinaryValueWriter.EncodeTable(value));

        // Header (6), table tag (1), count (4), key length (4): the first key.
        Assert.Equal(Encoding.UTF8.GetBytes("\U0001D11E"), fixture[15..19]);
        Assert.NotEqual(
            Convert.ToHexString(SerializationFixtures.Read("aval/key_order.rust.aval")),
            Convert.ToHexString(fixture));
        AssertValue(value, BinaryValueReader.DecodeTable(fixture), "$");
        AssertValue(value, BinaryValueReader.DecodeTable(SerializationFixtures.Read("aval/key_order.rust.aval")), "$");
    }

    [Fact]
    public void Aval_WriterRejectsNonFiniteFloatsAndUnknownRuntimeTypes()
    {
        Assert.Throws<InvalidOperationException>(() =>
            BinaryValueWriter.EncodeTable(Table(("v", double.NaN))));
        Assert.Throws<InvalidOperationException>(() =>
            BinaryValueWriter.EncodeTable(Table(("v", 1UL))));
    }

    [Fact]
    public void Aval_WriterWidensNarrowScalarsToTheWideTags()
    {
        byte[] narrow = BinaryValueWriter.EncodeTable(Table(("a", (byte)7), ("b", 0.5f)));
        byte[] wide = BinaryValueWriter.EncodeTable(Table(("a", 7L), ("b", 0.5)));

        Assert.Equal(Convert.ToHexString(wide), Convert.ToHexString(narrow));
    }

    private static void AssertValue(object expected, object actual, string path)
    {
        switch (expected)
        {
            case Dictionary<string, object> table:
                var actualTable = Assert.IsType<Dictionary<string, object>>(actual);
                Assert.Equal(table.Keys.Order(StringComparer.Ordinal), actualTable.Keys.Order(StringComparer.Ordinal));
                foreach ((string key, object value) in table)
                    AssertValue(value, actualTable[key], $"{path}.{key}");
                return;
            case List<object> items:
                var actualItems = Assert.IsType<List<object>>(actual);
                Assert.True(items.Count == actualItems.Count, $"{path}: {actualItems.Count} items, expected {items.Count}");
                for (int i = 0; i < items.Count; i++)
                    AssertValue(items[i], actualItems[i], $"{path}[{i}]");
                return;
            default:
                Assert.True(
                    expected.GetType() == actual.GetType() && expected.Equals(actual),
                    $"{path}: {actual} ({actual.GetType().Name}), expected {expected} ({expected.GetType().Name})");
                return;
        }
    }
}
