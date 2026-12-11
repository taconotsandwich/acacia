using System.Buffers.Binary;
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
        builder.ControlProperty(arguments, UiAbi.UiCommandTargetValue.value, value);
        ReadOnlySpan<byte> written = builder.Finish(UiAbi.UiPresentationCommand.WriteControlProperty, arguments);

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
        Assert.False(default(UiPropertyValue).TryGetBoolean(out _));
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
            UiPropertyValue.Boolean(true),
            UiPropertyValue.Integer(-12),
            UiPropertyValue.Number(3.5),
            UiPropertyValue.AssetId(Guid.Parse("00112233-4455-6677-8899-aabbccddeeff")),
            UiPropertyValue.Text("入場"),
            UiPropertyValue.Position(UiPosition2.Pixels(4, 8)),
            UiPropertyValue.Key(new(UiCollectionKeyKind.Text, 0, "alpha")),
            UiPropertyValue.Keys([new(UiCollectionKeyKind.Text, 0, "a"), new(UiCollectionKeyKind.Integer, 2, string.Empty)]),
            UiPropertyValue.Ranges([new(0, 2, "kw"), new(3, 5, string.Empty)]),
            UiPropertyValue.Range(new(4, 1, string.Empty)),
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

        // Non-control property value kinds are refused on the control wire surface.
        message = Answer(UiPropertyValue.Number(1));
        UiMessageBuilder.U32(message, record, (uint)UiPropertyValueKind.Color);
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

        message = Answer(UiPropertyValue.Ranges([new(0, 2, "kw")]));
        int ranges = (int)BinaryPrimitives.ReadUInt32LittleEndian(message.AsSpan(record + UiAbi.UiPropertyValue.Payload));
        UiMessageBuilder.U32(message, ranges + UiAbi.UiRange.@class, 8);
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));
    }
}
