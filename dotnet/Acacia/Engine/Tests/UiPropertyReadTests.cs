using System.Buffers.Binary;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class UiPropertyReadTests
{
    private const int Root = 32;
    private const int Arena = 48;

    /// <summary>
    /// The answer to a property read that carries <paramref name="value"/>.
    /// The value is written into a command the way a script writes it and the
    /// message is then turned into a result around those same bytes, so what
    /// the reader sees is what the builder wrote.
    /// </summary>
    private static byte[] Answer(UiPropertyValue value)
    {
        using var builder = new UiMessageBuilder();
        Span<byte> arguments = stackalloc byte[UiAbi.UiCommandTargetValue.Size];
        arguments.Clear();
        builder.Style(arguments, UiAbi.UiCommandTargetValue.value, value);
        ReadOnlySpan<byte> written = builder.Finish(UiAbi.UiPresentationCommand.TrySet, arguments);

        int result = (written.Length + 7) & ~7;
        byte[] message = new byte[result + UiAbi.UiCommandResult.Size];
        written.CopyTo(message);
        message.AsSpan(Root, Arena - Root).Clear();
        UiMessageBuilder.U32(message, 4, UiAbi.UiMessageRootKind.DirectResult);
        UiMessageBuilder.U32(message, 8, (uint)message.Length);
        UiMessageBuilder.U32(message, 16, (uint)UiAbi.UiDirectResult.Size);
        UiMessageBuilder.U32(message, 24, (uint)(message.Length - Arena));
        UiMessageBuilder.U32(message, Root, (uint)result);
        UiMessageBuilder.U32(message, Root + 4, 1);
        UiMessageBuilder.U64(message, result + UiAbi.UiCommandResult.command, 1);
        UiMessageBuilder.U32(message, result + UiAbi.UiCommandResult.value, UiAbi.UiCommandResultValue.Property);
        arguments.Slice(UiAbi.UiCommandTargetValue.value, UiAbi.UiPropertyValue.Size).CopyTo(message.AsSpan(Record(message)));
        return message;
    }

    /// <summary>Where the property value record sits in an answer.</summary>
    private static int Record(byte[] message) =>
        message.Length - UiAbi.UiCommandResult.Size
            + UiAbi.UiCommandResult.value + UiAbi.UiCommandResultValue.Payload;

    private static UiPropertyValue Read(byte[] message)
    {
        UiWire.Result answer = UiWire.DecodeResult(message);
        Assert.True(answer.Success);
        Assert.True(answer.Property.HasValue);
        return answer.Property.Value;
    }

    private static UiPropertyValue RoundTrip(UiPropertyValue value) => Read(Answer(value));

    private static (byte[] Record, byte[] Arena) Encode(UiPropertyValue value)
    {
        byte[] record = new byte[UiPropertyValue.ByteLength];
        byte[] arena = new byte[value.ArenaByteLength];
        value.WriteTo(record);
        value.WriteArenaTo(arena);
        return (record, arena);
    }

    [Fact]
    public void ScalarsReadBackAsTheKindTheyWereWritten()
    {
        Assert.True(RoundTrip(UiPropertyValue.Number(0.75)).TryGetNumber(out double number));
        Assert.Equal(0.75, number);
        Assert.True(RoundTrip(UiPropertyValue.Integer(-3)).TryGetInteger(out long integer));
        Assert.Equal(-3, integer);
        Assert.True(RoundTrip(UiPropertyValue.Boolean(true)).TryGetBoolean(out bool flag));
        Assert.True(flag);
        Assert.True(RoundTrip(UiPropertyValue.Keyword(UiKeywordId.Absolute)).TryGetKeyword(out UiKeywordId keyword));
        Assert.Equal(UiKeywordId.Absolute, keyword);
        Assert.True(RoundTrip(UiPropertyValue.Percent(40)).TryGetLength(out UiLengthPercentage length));
        Assert.Equal(UiLengthPercentage.Percent(40), length);
        Assert.True(RoundTrip(UiPropertyValue.Angle(1.5f)).TryGetAngle(out float radians));
        Assert.Equal(1.5f, radians);
        Assert.True(RoundTrip(UiPropertyValue.Duration(-0.25f)).TryGetDuration(out float seconds));
        Assert.Equal(-0.25f, seconds);
        Assert.True(RoundTrip(UiPropertyValue.Color(1, 0.25f, 0.5f, 1)).TryGetColor(out Color color));
        Assert.Equal(new Color(1, 0.25f, 0.5f, 1), color);
        Assert.True(RoundTrip(UiPropertyValue.Color(new Color(1, 0.25f, 0.5f, 1))).TryGetColor(out Color structColor));
        Assert.Equal(new Color(1, 0.25f, 0.5f, 1), structColor);
        Guid asset = Guid.Parse("00112233-4455-6677-8899-aabbccddeeff");
        Assert.True(RoundTrip(UiPropertyValue.AssetId(asset)).TryGetAssetId(out Guid readAsset));
        Assert.Equal(asset, readAsset);
        Assert.True(RoundTrip(UiPropertyValue.Position(UiPosition2.Pixels(3, 4))).TryGetPosition(out UiPosition2 position));
        Assert.Equal(UiPosition2.Pixels(3, 4), position);
    }

    [Fact]
    public void AReaderOfAnotherKindLeavesItsResultEmpty()
    {
        UiPropertyValue number = RoundTrip(UiPropertyValue.Number(2));
        Assert.False(number.TryGetText(out string text));
        Assert.Equal(string.Empty, text);
        Assert.False(number.TryGetInteger(out long integer));
        Assert.Equal(0, integer);
        Assert.False(number.TryGetKeys(out var keys));
        Assert.Empty(keys);
        // A default value says Keyword and carries nothing.
        Assert.False(default(UiPropertyValue).TryGetKeyword(out _));
    }

    [Fact]
    public void TextAndKeysSurviveTheMessage()
    {
        Assert.True(RoundTrip(UiPropertyValue.Text("入場 status")).TryGetText(out string text));
        Assert.Equal("入場 status", text);
        Assert.True(RoundTrip(UiPropertyValue.Text(string.Empty)).TryGetText(out text));
        Assert.Equal(string.Empty, text);

        var named = new UiCollectionKey(UiCollectionKeyKind.Text, 0, "typed key");
        Assert.True(RoundTrip(UiPropertyValue.Key(named)).TryGetKey(out UiCollectionKey key));
        Assert.Equal(named, key);
        var numbered = new UiCollectionKey(UiCollectionKeyKind.Integer, 7, string.Empty);
        Assert.True(RoundTrip(UiPropertyValue.Key(numbered)).TryGetKey(out key));
        Assert.Equal(numbered, key);

        UiCollectionKey[] written = [
            new(UiCollectionKeyKind.Integer, 0, string.Empty),
            new(UiCollectionKeyKind.Text, 0, string.Empty),
            named,
        ];
        Assert.True(RoundTrip(UiPropertyValue.Keys(written)).TryGetKeys(out var keys));
        Assert.Equal(written, keys);
        Assert.True(RoundTrip(UiPropertyValue.Keys([])).TryGetKeys(out keys));
        Assert.Empty(keys);
    }

    [Fact]
    public void TextRangesSurviveTheMessage()
    {
        UiTextRange[] written = [
            new(0, 4, "keyword"),
            new(4, 4, string.Empty),
            new(6, 12, "入場"),
        ];
        Assert.True(RoundTrip(UiPropertyValue.Ranges(written)).TryGetRanges(out var ranges));
        Assert.Equal(written, ranges);
        Assert.True(RoundTrip(UiPropertyValue.Ranges([])).TryGetRanges(out ranges));
        Assert.Empty(ranges);
        Assert.False(RoundTrip(UiPropertyValue.Number(1)).TryGetRanges(out ranges));
        Assert.Empty(ranges);
    }

    [Fact]
    public void ATextSelectionSurvivesTheMessage()
    {
        UiTextRange leftwards = new(5, 1, string.Empty);
        Assert.True(RoundTrip(UiPropertyValue.Range(leftwards)).TryGetRange(out var range));
        Assert.Equal(leftwards, range);
        Assert.True(RoundTrip(UiPropertyValue.Range(new(0, 4, "keyword"))).TryGetRange(out range));
        Assert.Equal(new UiTextRange(0, 4, "keyword"), range);
        Assert.False(RoundTrip(UiPropertyValue.Ranges([leftwards])).TryGetRange(out range));
        Assert.Equal(default, range);
    }

    [Fact]
    public void ARectIsReadFromItsRecord()
    {
        byte[] message = Answer(UiPropertyValue.Number(0));
        Span<byte> record = message.AsSpan(Record(message), UiAbi.UiPropertyValue.Size);
        record.Clear();
        UiMessageBuilder.U32(record, 0, (uint)UiPropertyValueKind.Rect);
        Span<byte> rect = record[UiAbi.UiPropertyValue.Payload..];
        UiMessageBuilder.U64(rect, UiAbi.UiElementRect.window, 5);
        UiMessageBuilder.F32(rect, UiAbi.UiElementRect.x, 10);
        UiMessageBuilder.F32(rect, UiAbi.UiElementRect.y, 20);
        UiMessageBuilder.F32(rect, UiAbi.UiElementRect.width, 30);
        UiMessageBuilder.F32(rect, UiAbi.UiElementRect.height, 40);
        Assert.True(Read(message).TryGetRect(out UiElementRect read));
        Assert.Equal(new UiElementRect(5, new(10, 20), new(30, 40)), read);
    }

    [Fact]
    public void AValueReadBackIsWrittenAgainByteForByte()
    {
        UiPropertyValue[] values = [
            UiPropertyValue.Transforms([UiTransformOp.Scale(2, 3), UiTransformOp.Rotate(1)]),
            UiPropertyValue.Transforms([
                UiTransformOp.Perspective(400), UiTransformOp.TranslateZ(-5), UiTransformOp.Rotate3d(1, 1, 0, 0.5f),
                UiTransformOp.Scale3d(1, 2, -1), UiTransformOp.Matrix3d([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 3, 4, 0, 1]),
            ]),
            UiPropertyValue.Tracks([
                UiTrack.Repeat(1, 2, 3), UiTrack.MinMax(3), UiTrack.FitContent(UiLengthPercentage.Percent(50)),
                UiTrack.Length(UiLengthPercentage.Pixels(20)), UiTrack.Fraction(1),
            ]),
            UiPropertyValue.Shadows([new(default, default, default, default, Color.White)]),
            UiPropertyValue.Filters([UiFilterItem.Brightness(2)]),
            UiPropertyValue.TimingFunctions([Ease.Steps(4)]),
            UiPropertyValue.Properties([UiPropertyId.Opacity, UiPropertyId.Color]),
            UiPropertyValue.AnimationNames(["fade", null, "入場"]),
            UiPropertyValue.AnimationNames([]),
            UiPropertyValue.LinearGradient(0.5f, [
                new(new Color(1, 0, 0, 1)),
                new(new Color(0, 0, 0, 1), UiLengthPercentage.Percent(80)),
            ]),
            UiPropertyValue.ClipPolygon([UiPosition2.Pixels(0, 0), UiPosition2.Pixels(4, 0), UiPosition2.Pixels(0, 4)]),
            UiPropertyValue.ClipCircle(UiLengthPercentage.Percent(50), UiPosition2.Pixels(1, 2)),
            UiPropertyValue.Keys([new(UiCollectionKeyKind.Text, 0, "a"), new(UiCollectionKeyKind.Integer, 2, string.Empty)]),
            UiPropertyValue.Ranges([new(0, 2, "kw"), new(3, 5, string.Empty)]),
            UiPropertyValue.Range(new(4, 1, string.Empty)),
            UiPropertyValue.Vec2(1.5f, -2.5f),
            UiPropertyValue.Vec3(1f, 2f, 3f),
            UiPropertyValue.Vec4(0.1f, 0.2f, 0.3f, 0.4f),
        ];
        foreach (UiPropertyValue value in values)
        {
            UiPropertyValue read = RoundTrip(value);
            Assert.Equal(value.Kind, read.Kind);
            Assert.Equal(Encode(value).Record, Encode(read).Record);
            Assert.Equal(Encode(value).Arena, Encode(read).Arena);
        }
    }

    [Fact]
    public void MalformedPropertyAnswersAreRefused()
    {
        byte[] message = Answer(UiPropertyValue.Number(1));
        int record = Record(message);
        UiMessageBuilder.U32(message, record, UiAbi.UiPropertyValue.Vec4 + 1);
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));

        message = Answer(UiPropertyValue.Number(1));
        message[record + 4] = 1;
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));

        // A number uses eight payload bytes; the rest must stay zero.
        message = Answer(UiPropertyValue.Number(1));
        message[record + UiAbi.UiPropertyValue.Payload + 8] = 1;
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));

        message = Answer(UiPropertyValue.Text("ok"));
        int text = (int)BinaryPrimitives.ReadUInt32LittleEndian(message.AsSpan(record + UiAbi.UiPropertyValue.Payload));
        message[text] = 0xff;
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));

        message = Answer(UiPropertyValue.Text("ok"));
        UiMessageBuilder.U32(message, record + UiAbi.UiPropertyValue.Payload, (uint)message.Length);
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));

        message = Answer(UiPropertyValue.AnimationNames(["fade"]));
        int names = (int)BinaryPrimitives.ReadUInt32LittleEndian(message.AsSpan(record + UiAbi.UiPropertyValue.Payload));
        UiMessageBuilder.U32(message, names, 8);
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));
    }
}
