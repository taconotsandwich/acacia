using System.Buffers.Binary;
using System.Numerics;
using System.Text;
using System.Text.RegularExpressions;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class UiPropertyValueTests
{
    private static (byte[] Value, byte[] Arena) Encode(UiPropertyValue value)
    {
        byte[] record = new byte[UiPropertyValue.ByteLength];
        byte[] arena = new byte[value.ArenaByteLength];
        value.WriteTo(record);
        value.WriteArenaTo(arena);
        return (record, arena);
    }

    private static uint UInt(byte[] bytes, int offset) =>
        BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(offset));

    private static int RecordSize(string name)
    {
        string manifest = File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "Fixtures/ui-abi-manifest.txt"));
        Match match = Regex.Match(manifest, $@"(?m)^(?:record|union) {Regex.Escape(name)} size=(\d+)");
        Assert.True(match.Success, $"Missing native ABI record {name}");
        return int.Parse(match.Groups[1].Value);
    }

    [Fact]
    public void ControlPropertyValuesEncodeExpectedRecordSizesAndUtf8()
    {
        Assert.Equal(RecordSize("UiPropertyValue"), UiPropertyValue.ByteLength);
        Assert.Equal("入場", Encoding.UTF8.GetString(Encode(UiPropertyValue.Text("入場")).Arena));

        (byte[] rangeRecord, byte[] rangeArena) = Encode(UiPropertyValue.Ranges([
            new(0, 3, "kw"),
            new(4, 6, string.Empty),
        ]));
        Assert.Equal((uint)UiPropertyValueKind.RangeList, UInt(rangeRecord, 0));
        Assert.Equal(2u, UInt(rangeRecord, 12));
        Assert.Equal(2 * RecordSize("UiRange") + 2, rangeArena.Length);
        Assert.All(rangeRecord[16..], b => Assert.Equal((byte)0, b));

        Assert.Throws<ArgumentOutOfRangeException>(() => UiPropertyValue.Number(double.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiPropertyValue.Number(double.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            UiPropertyValue.Position(UiPosition2.Pixels(float.NaN, 0f)));
    }

    [Fact]
    public void CanonicalUiValueShapesMatchProjectedKinds()
    {
        Assert.Null(UiValue.None.Instance.ValueShape);
        Assert.Equal(ValueShape.Bool, new UiValue.Boolean(false).ValueShape);
        Assert.Equal(ValueShape.Int, new UiValue.Integer(7).ValueShape);
        Assert.Equal(ValueShape.Float, new UiValue.Number(1.5).ValueShape);
        Assert.Equal(ValueShape.String, new UiValue.Text("hi").ValueShape);
        Assert.Equal(ValueShape.Color, new UiValue.Color(new(1, 0, 0, 1)).ValueShape);
        Assert.Equal(ValueShape.Asset, new UiValue.AssetId(Guid.Empty).ValueShape);
        Assert.Equal(ValueShape.String, new UiValue.CollectionKey(new(UiCollectionKeyKind.Text, 0, "row")).ValueShape);
        Assert.Equal(ValueShape.List, new UiValue.CollectionKeys([]).ValueShape);
        Assert.Equal(ValueShape.Vec2, new UiValue.Vec2(new Vector2(1.5f, -2.5f)).ValueShape);
        Assert.Equal(ValueShape.Vec3, new UiValue.Vec3(new Vector3(1f, 2f, 3f)).ValueShape);
        Assert.Equal(ValueShape.Vec4, new UiValue.Vec4(new Vector4(0.1f, 0.2f, 0.3f, 0.4f)).ValueShape);
    }

    [Fact]
    public void ControlPropertyValueAndKindAreNotPublic()
    {
        Assert.False(typeof(UiPropertyValue).IsPublic);
        Assert.False(typeof(UiPropertyValueKind).IsPublic);
    }
}
