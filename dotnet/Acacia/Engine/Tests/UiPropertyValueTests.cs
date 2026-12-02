using System.Buffers.Binary;
using System.Numerics;
using System.Text;
using System.Text.RegularExpressions;
using Acacia.Engine.Mathematics;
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

    private static float Float(byte[] bytes, int offset) =>
        BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset));

    private static int RecordSize(string name)
    {
        string manifest = File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "Fixtures/ui-abi-manifest.txt"));
        Match match = Regex.Match(manifest, $@"(?m)^(?:record|union) {Regex.Escape(name)} size=(\d+)");
        Assert.True(match.Success, $"Missing native ABI record {name}");
        return int.Parse(match.Groups[1].Value);
    }

    [Fact]
    public void OrderedTransformsOwnTheirArenaAndLeaveUnusedPayloadZero()
    {
        UiTransformOp[] operations = [
            UiTransformOp.Scale(2, 3),
            UiTransformOp.Translate(new(UiLengthPercentage.Pixels(10), UiLengthPercentage.Percent(20))),
        ];
        UiPropertyValue value = UiPropertyValue.Transforms(operations);
        operations[0] = UiTransformOp.Rotate(1);
        (byte[] record, byte[] arena) = Encode(value);
        Assert.Equal((uint)UiPropertyValueKind.TransformList, UInt(record, 0));
        Assert.Equal(0u, UInt(record, 8));
        Assert.Equal(2u, UInt(record, 12));
        Assert.Equal(2 * RecordSize("UiTransformOp"), arena.Length);
        Assert.Equal(1u, UInt(arena, 0));
        Assert.Equal(2f, Float(arena, 4));
        Assert.Equal(3f, Float(arena, 8));
        int second = RecordSize("UiTransformOp");
        Assert.Equal(0u, UInt(arena, second));
        Assert.Equal(10f, Float(arena, second + 4));
        Assert.Equal(20f, Float(arena, second + 12));
        Assert.Equal((uint)UiLengthPercentageUnit.Percent, UInt(arena, second + 16));
        Assert.All(record[16..], b => Assert.Equal((byte)0, b));
        arena[0] = 255;
        Assert.Equal(1u, UInt(Encode(value).Arena, 0));
    }

    [Fact]
    public void AnimationNamesUseNestedUtf8ReferencesAndCanonicalEmptyNames()
    {
        (byte[] record, byte[] arena) = Encode(UiPropertyValue.AnimationNames(["fade", null, "入場"]));
        Assert.Equal(3u, UInt(record, 12));
        Assert.Equal(24u, UInt(arena, 0));
        Assert.Equal(4u, UInt(arena, 4));
        Assert.Equal(0u, UInt(arena, 8));
        Assert.Equal(0u, UInt(arena, 12));
        Assert.Equal(28u, UInt(arena, 16));
        Assert.Equal(6u, UInt(arena, 20));
        Assert.Equal("fade入場", Encoding.UTF8.GetString(arena.AsSpan(24)));
        (byte[] empty, byte[] noArena) = Encode(UiPropertyValue.AnimationNames([]));
        Assert.Equal(0u, UInt(empty, 8));
        Assert.Equal(0u, UInt(empty, 12));
        Assert.Empty(noArena);
    }

    [Fact]
    public void GradientStopsRetainOptionalPositionsAndClipShapesUseFullPayload()
    {
        (byte[] record, byte[] arena) = Encode(UiPropertyValue.LinearGradient(0.5f, [
            new(new Color(1, 0, 0, 1)),
            new(new Color(0, 0, 0, 1), UiLengthPercentage.Percent(80)),
        ]));
        Assert.Equal(0.5f, Float(record, 12));
        Assert.Equal(2u, UInt(record, 36));
        Assert.Equal(2 * RecordSize("UiGradientStop"), arena.Length);
        Assert.Equal(0u, UInt(arena, 16));
        Assert.Equal(1u, UInt(arena, 48));
        Assert.Equal(0u, UInt(arena, 52));
        Assert.Equal(80f, Float(arena, 56));
        Assert.Equal((uint)UiLengthPercentageUnit.Percent, UInt(arena, 60));

        UiPosition2 radius = new(UiLengthPercentage.Pixels(4), UiLengthPercentage.Pixels(4));
        (byte[] inset, _) = Encode(UiPropertyValue.ClipInset(default, new(default, default, default, radius)));
        Assert.Equal(1u, UInt(inset, 8));
        Assert.Equal(4f, Float(inset, 92));
        Assert.Equal(4f, Float(inset, 100));
        Assert.All(inset[108..], b => Assert.Equal((byte)0, b));
    }

    [Fact]
    public void ConicGradientWritesItsStartAngleAndCentre()
    {
        UiPosition2 center = new(UiLengthPercentage.Percent(25), UiLengthPercentage.Percent(75));
        (byte[] record, byte[] arena) = Encode(UiPropertyValue.ConicGradient(1.5f, center, [
            new(new Color(0, 0, 0, 1), UiLengthPercentage.Percent(25)),
            new(new Color(0, 0, 0, 0), UiLengthPercentage.Percent(25)),
        ]));
        Assert.Equal(2u, UInt(record, 8));
        Assert.Equal(1.5f, Float(record, 12));
        Assert.Equal(25f, Float(record, 16));
        Assert.Equal(75f, Float(record, 24));
        Assert.Equal(2u, UInt(record, 36));
        Assert.Equal(2 * RecordSize("UiGradientStop"), arena.Length);
    }

    [Fact]
    public void ThreeDimensionalTransformsWriteTheirKindAndNumbers()
    {
        float[] columns = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, -0.0025f, 10, 20, 0, 1];
        UiTransformOp[] operations = [
            UiTransformOp.TranslateZ(5),
            UiTransformOp.Scale3d(1, 2, 3),
            UiTransformOp.Rotate3d(0, 1, 0, 0.5f),
            UiTransformOp.Perspective(400),
            UiTransformOp.Matrix3d(columns),
        ];
        (_, byte[] arena) = Encode(UiPropertyValue.Transforms(operations));
        int stride = RecordSize("UiTransformOp");
        Assert.Equal(5 * stride, arena.Length);
        Assert.Equal(3u, UInt(arena, 0));
        Assert.Equal(5f, Float(arena, 4));
        Assert.Equal(4u, UInt(arena, stride));
        Assert.Equal(3f, Float(arena, stride + 12));
        Assert.Equal(5u, UInt(arena, 2 * stride));
        Assert.Equal(1f, Float(arena, 2 * stride + 8));
        Assert.Equal(0.5f, Float(arena, 2 * stride + 16));
        Assert.Equal(6u, UInt(arena, 3 * stride));
        Assert.Equal(400f, Float(arena, 3 * stride + 4));
        Assert.Equal(7u, UInt(arena, 4 * stride));
        for (int index = 0; index < columns.Length; index++)
            Assert.Equal(columns[index], Float(arena, 4 * stride + 4 + 4 * index));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTransformOp.Perspective(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTransformOp.Matrix3d(columns.AsSpan(1)));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTransformOp.Rotate3d(0, float.NaN, 0, 1));
    }

    [Fact]
    public void AllListFactoriesEncodeTheDeclaredRecordSizes()
    {
        Assert.Equal(RecordSize("UiTrack"), UiPropertyValue.Tracks([UiTrack.Fraction(2)]).ArenaByteLength);
        Assert.Equal(RecordSize("UiFilterItem"), UiPropertyValue.Filters([UiFilterItem.Brightness(2)]).ArenaByteLength);
        Assert.Equal(RecordSize("UiShadow"), UiPropertyValue.Shadows([new(default, default, default, default, Color.White)]).ArenaByteLength);
        Assert.Equal(RecordSize("UiEase"), UiPropertyValue.TimingFunctions([Ease.Steps(4)]).ArenaByteLength);
        Assert.Equal(4, UiPropertyValue.Properties([UiPropertyId.Opacity]).ArenaByteLength);
        Assert.Equal(-0.25f, Float(Encode(UiPropertyValue.Duration(-0.25f)).Value, 8));
        Assert.Equal("入場", Encoding.UTF8.GetString(Encode(UiPropertyValue.Text("入場")).Arena));
    }

    [Fact]
    public void DropShadowFiltersCarryTheirColourOrDeferToTheElementColour()
    {
        (_, byte[] arena) = Encode(UiPropertyValue.Filters([
            UiFilterItem.DropShadow(
                UiLengthPercentage.Pixels(2), UiLengthPercentage.Pixels(-3), UiLengthPercentage.Pixels(4),
                new Color(1, 0, 0, 0.5f)),
            UiFilterItem.DropShadow(default, default, default),
        ]));
        int second = RecordSize("UiFilterItem");
        Assert.Equal(2 * second, arena.Length);
        Assert.Equal(6u, UInt(arena, 0));
        Assert.Equal(2f, Float(arena, 4));
        Assert.Equal(-3f, Float(arena, 12));
        Assert.Equal(4f, Float(arena, 20));
        Assert.Equal(1f, Float(arena, 28));
        Assert.Equal(0.5f, Float(arena, 40));
        Assert.Equal(0u, UInt(arena, 44));
        Assert.Equal(6u, UInt(arena, second));
        Assert.Equal(1u, UInt(arena, second + 44));
    }

    [Fact]
    public void InvalidCompoundGeometryAndNonfiniteValuesAreRejected()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTransformOp.Scale(float.PositiveInfinity, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiFilterItem.Blur(UiLengthPercentage.Pixels(-1)));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiFilterItem.DropShadow(default, default, UiLengthPercentage.Pixels(-1)));
        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.CubicBezier(2, 0, 0, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.Steps(1, StepPosition.JumpNone));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiPropertyValue.LinearGradient(0, [new(Color.White)]));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiPropertyValue.ClipPolygon([default, default]));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiPropertyValue.Angle(float.NaN));
    }

    [Fact]
    public void CompositeTracksAddressChildrenInTheSameFlatList()
    {
        (_, byte[] arena) = Encode(UiPropertyValue.Tracks([
            UiTrack.Repeat(1, 2, 3), UiTrack.MinMax(3), UiTrack.FitContent(UiLengthPercentage.Percent(50)),
            UiTrack.Length(UiLengthPercentage.Pixels(20)), UiTrack.Fraction(1),
        ]));
        Assert.Equal(7u, UInt(arena, 0));
        Assert.Equal(1u, UInt(arena, 16));
        Assert.Equal(2u, UInt(arena, 20));
        Assert.Equal(3u, UInt(arena, 28));
        Assert.Equal(5u, UInt(arena, 32));
        Assert.Equal(3u, UInt(arena, 48));
        Assert.Equal(2u, UInt(arena, 52));
        Assert.Equal(6u, UInt(arena, 64));
        Assert.Equal(50f, Float(arena, 68));
        Assert.Equal(1u, UInt(arena, 72));
        Assert.Equal(1u, UInt(Encode(UiPropertyValue.Tracks([UiTrack.AutoFill(1, 1), UiTrack.Auto])).Arena, 24));
        Assert.Equal(2u, UInt(Encode(UiPropertyValue.Tracks([UiTrack.AutoFit(1, 1), UiTrack.Auto])).Arena, 24));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTrack.Repeat(1, 1, 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTrack.Repeat(1, 1, 65536));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTrack.Repeat(1, 1, 10001));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTrack.Repeat(1, 2, 65535));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTrack.AutoFit(1, 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTrack.MinMax(uint.MaxValue));
        Assert.Throws<ArgumentOutOfRangeException>(() => UiTrack.FitContent(UiLengthPercentage.Pixels(-1)));
    }

    [Fact]
    public void CanonicalValueShapesMatchProjectedKindsAndUnits()
    {
        Assert.Equal(ValueShape.Id, UiPropertyValue.Keyword(UiKeywordId.Absolute).ValueShape);
        Assert.Equal(ValueShape.Bool, UiPropertyValue.Boolean(true).ValueShape);
        Assert.Equal(ValueShape.Int, UiPropertyValue.Integer(3).ValueShape);
        Assert.Equal(ValueShape.Float, UiPropertyValue.Number(1.5).ValueShape);
        Assert.Equal(ValueShape.Length, UiPropertyValue.Pixels(8).ValueShape);
        Assert.Equal(ValueShape.Length, UiPropertyValue.Percent(50).ValueShape);
        Assert.Null(UiPropertyValue.Length(2, UiLengthPercentageUnit.Em).ValueShape);
        Assert.Equal(ValueShape.Float, UiPropertyValue.Angle(0.5f).ValueShape);
        Assert.Equal(ValueShape.Float, UiPropertyValue.Duration(0.25f).ValueShape);
        Assert.Equal(ValueShape.Color, UiPropertyValue.Color(1, 0, 0, 1).ValueShape);
        Assert.Equal(ValueShape.Asset, UiPropertyValue.AssetId(Guid.Empty).ValueShape);
        Assert.Equal(ValueShape.String, UiPropertyValue.Text("hi").ValueShape);
        Assert.Equal(ValueShape.List, UiPropertyValue.Properties([UiPropertyId.Opacity]).ValueShape);
        Assert.Equal(ValueShape.Int, UiPropertyValue.Key(new(UiCollectionKeyKind.Integer, 7, string.Empty)).ValueShape);
        Assert.Equal(ValueShape.String, UiPropertyValue.Key(new(UiCollectionKeyKind.Text, 0, "k")).ValueShape);
        Assert.Null(UiPropertyValue.Position(0, UiLengthPercentageUnit.Px, 0, UiLengthPercentageUnit.Px).ValueShape);

        Assert.Null(UiValue.None.Instance.ValueShape);
        Assert.Equal(ValueShape.Bool, new UiValue.Boolean(false).ValueShape);
        Assert.Equal(ValueShape.String, new UiValue.CollectionKey(new(UiCollectionKeyKind.Text, 0, "row")).ValueShape);
        Assert.Equal(ValueShape.List, new UiValue.CollectionKeys([]).ValueShape);
    }

    [Fact]
    public void VectorPropertyValuesEncodeAndReadWithCanonicalShapes()
    {
        UiPropertyValue v2 = UiPropertyValue.Vec2(1.5f, -2.5f);
        Assert.Equal(ValueShape.Vec2, v2.ValueShape);
        Assert.True(v2.TryGetVec2(out var out2));
        Assert.Equal(new Vector2(1.5f, -2.5f), out2);
        Assert.Equal(8, UiPropertyValueLayout.PayloadBytes(UiPropertyValueKind.Vec2));

        UiPropertyValue v3 = UiPropertyValue.Vec3(1f, 2f, 3f);
        Assert.Equal(ValueShape.Vec3, v3.ValueShape);
        Assert.True(v3.TryGetVec3(out var out3));
        Assert.Equal(new Vector3(1f, 2f, 3f), out3);
        Assert.Equal(12, UiPropertyValueLayout.PayloadBytes(UiPropertyValueKind.Vec3));

        UiPropertyValue v4 = UiPropertyValue.Vec4(0.1f, 0.2f, 0.3f, 0.4f);
        Assert.Equal(ValueShape.Vec4, v4.ValueShape);
        Assert.True(v4.TryGetVec4(out var out4));
        Assert.Equal(new Vector4(0.1f, 0.2f, 0.3f, 0.4f), out4);
        Assert.Equal(16, UiPropertyValueLayout.PayloadBytes(UiPropertyValueKind.Vec4));
    }
}
