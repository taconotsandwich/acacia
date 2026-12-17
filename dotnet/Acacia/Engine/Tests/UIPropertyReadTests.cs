using System.Buffers.Binary;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class UIPropertyReadTests
{
    private const int Root = 32;
    private const int Arena = 48;

    /// <summary>
    /// The answer to a property read that carries <paramref name="value"/>.
    /// The value is written into a command the way a script writes it and the
    /// message is then turned into a result around those same bytes, so what
    /// the reader sees is what the builder wrote.
    /// </summary>
    private static byte[] Answer(UIPropertyValue value)
    {
        using var builder = new UIMessageBuilder();
        Span<byte> arguments = stackalloc byte[UIAbi.UICommandTargetValue.Size];
        arguments.Clear();
        builder.ControlProperty(arguments, UIAbi.UICommandTargetValue.value, value);
        ReadOnlySpan<byte> written = builder.Finish(UIAbi.UIPresentationCommand.WriteControlProperty, arguments);

        int result = (written.Length + 7) & ~7;
        byte[] message = new byte[result + UIAbi.UICommandResult.Size];
        written.CopyTo(message);
        message.AsSpan(Root, Arena - Root).Clear();
        UIMessageBuilder.U32(message, 4, UIAbi.UIMessageRootKind.DirectResult);
        UIMessageBuilder.U32(message, 8, (uint)message.Length);
        UIMessageBuilder.U32(message, 16, (uint)UIAbi.UIDirectResult.Size);
        UIMessageBuilder.U32(message, 24, (uint)(message.Length - Arena));
        UIMessageBuilder.U32(message, Root, (uint)result);
        UIMessageBuilder.U32(message, Root + 4, 1);
        UIMessageBuilder.U64(message, result + UIAbi.UICommandResult.command, 1);
        UIMessageBuilder.U32(message, result + UIAbi.UICommandResult.value, UIAbi.UICommandResultValue.Property);
        arguments
            .Slice(UIAbi.UICommandTargetValue.value, UIAbi.UIPropertyValue.Size)
            .CopyTo(message.AsSpan(Record(message)));
        return message;
    }

    /// <summary>Where the property value record sits in an answer.</summary>
    private static int Record(byte[] message) =>
        message.Length - UIAbi.UICommandResult.Size + UIAbi.UICommandResult.value + UIAbi.UICommandResultValue.Payload;

    private static UIPropertyValue Read(byte[] message)
    {
        UIWire.Result answer = UIWire.DecodeResult(message);
        Assert.True(answer.Success);
        Assert.True(answer.Property.HasValue);
        return answer.Property.Value;
    }

    private static UIPropertyValue RoundTrip(UIPropertyValue value) => Read(Answer(value));

    private static (byte[] Record, byte[] Arena) Encode(UIPropertyValue value)
    {
        byte[] record = new byte[UIPropertyValue.ByteLength];
        byte[] arena = new byte[value.ArenaByteLength];
        value.WriteTo(record);
        value.WriteArenaTo(arena);
        return (record, arena);
    }

    [Fact]
    public void ScalarsReadBackAsTheKindTheyWereWritten()
    {
        Assert.True(RoundTrip(UIPropertyValue.Number(0.75)).TryGetNumber(out double number));
        Assert.Equal(0.75, number);
        Assert.True(RoundTrip(UIPropertyValue.Integer(-3)).TryGetInteger(out long integer));
        Assert.Equal(-3, integer);
        Assert.True(RoundTrip(UIPropertyValue.Boolean(true)).TryGetBoolean(out bool flag));
        Assert.True(flag);
        Guid asset = Guid.Parse("00112233-4455-6677-8899-aabbccddeeff");
        Assert.True(RoundTrip(UIPropertyValue.AssetId(asset)).TryGetAssetId(out Guid readAsset));
        Assert.Equal(asset, readAsset);
        Assert.True(
            RoundTrip(UIPropertyValue.Position(UIPosition2.Pixels(3, 4))).TryGetPosition(out UIPosition2 position)
        );
        Assert.Equal(UIPosition2.Pixels(3, 4), position);
    }

    [Fact]
    public void AReaderOfAnotherKindLeavesItsResultEmpty()
    {
        UIPropertyValue number = RoundTrip(UIPropertyValue.Number(2));
        Assert.False(number.TryGetText(out string text));
        Assert.Equal(string.Empty, text);
        Assert.False(number.TryGetInteger(out long integer));
        Assert.Equal(0, integer);
        Assert.False(number.TryGetKeys(out var keys));
        Assert.Empty(keys);
        Assert.False(default(UIPropertyValue).TryGetBoolean(out _));
    }

    [Fact]
    public void TextAndKeysSurviveTheMessage()
    {
        Assert.True(RoundTrip(UIPropertyValue.Text("入場 status")).TryGetText(out string text));
        Assert.Equal("入場 status", text);
        Assert.True(RoundTrip(UIPropertyValue.Text(string.Empty)).TryGetText(out text));
        Assert.Equal(string.Empty, text);

        var named = new UICollectionKey(UICollectionKeyKind.Text, 0, "typed key");
        Assert.True(RoundTrip(UIPropertyValue.Key(named)).TryGetKey(out UICollectionKey key));
        Assert.Equal(named, key);
        var numbered = new UICollectionKey(UICollectionKeyKind.Integer, 7, string.Empty);
        Assert.True(RoundTrip(UIPropertyValue.Key(numbered)).TryGetKey(out key));
        Assert.Equal(numbered, key);

        UICollectionKey[] written =
        [
            new(UICollectionKeyKind.Integer, 0, string.Empty),
            new(UICollectionKeyKind.Text, 0, string.Empty),
            named,
        ];
        Assert.True(RoundTrip(UIPropertyValue.Keys(written)).TryGetKeys(out var keys));
        Assert.Equal(written, keys);
        Assert.True(RoundTrip(UIPropertyValue.Keys([])).TryGetKeys(out keys));
        Assert.Empty(keys);
    }

    [Fact]
    public void TextRangesSurviveTheMessage()
    {
        UITextRange[] written = [new(0, 4, "keyword"), new(4, 4, string.Empty), new(6, 12, "入場")];
        Assert.True(RoundTrip(UIPropertyValue.Ranges(written)).TryGetRanges(out var ranges));
        Assert.Equal(written, ranges);
        Assert.True(RoundTrip(UIPropertyValue.Ranges([])).TryGetRanges(out ranges));
        Assert.Empty(ranges);
        Assert.False(RoundTrip(UIPropertyValue.Number(1)).TryGetRanges(out ranges));
        Assert.Empty(ranges);
    }

    [Fact]
    public void ATextSelectionSurvivesTheMessage()
    {
        UITextRange leftwards = new(5, 1, string.Empty);
        Assert.True(RoundTrip(UIPropertyValue.Range(leftwards)).TryGetRange(out var range));
        Assert.Equal(leftwards, range);
        Assert.True(RoundTrip(UIPropertyValue.Range(new(0, 4, "keyword"))).TryGetRange(out range));
        Assert.Equal(new UITextRange(0, 4, "keyword"), range);
        Assert.False(RoundTrip(UIPropertyValue.Ranges([leftwards])).TryGetRange(out range));
        Assert.Equal(default, range);
    }

    [Fact]
    public void ARectIsReadFromItsRecord()
    {
        byte[] message = Answer(UIPropertyValue.Number(0));
        Span<byte> record = message.AsSpan(Record(message), UIAbi.UIPropertyValue.Size);
        record.Clear();
        UIMessageBuilder.U32(record, 0, (uint)UIPropertyValueKind.Rect);
        Span<byte> rect = record[UIAbi.UIPropertyValue.Payload..];
        UIMessageBuilder.U64(rect, UIAbi.UIElementRect.window, 5);
        UIMessageBuilder.F32(rect, UIAbi.UIElementRect.x, 10);
        UIMessageBuilder.F32(rect, UIAbi.UIElementRect.y, 20);
        UIMessageBuilder.F32(rect, UIAbi.UIElementRect.width, 30);
        UIMessageBuilder.F32(rect, UIAbi.UIElementRect.height, 40);
        Assert.True(Read(message).TryGetRect(out UIElementRect read));
        Assert.Equal(new UIElementRect(5, new(10, 20), new(30, 40)), read);
    }

    [Fact]
    public void AValueReadBackIsWrittenAgainByteForByte()
    {
        UIPropertyValue[] values =
        [
            UIPropertyValue.Boolean(true),
            UIPropertyValue.Integer(-12),
            UIPropertyValue.Number(3.5),
            UIPropertyValue.AssetId(Guid.Parse("00112233-4455-6677-8899-aabbccddeeff")),
            UIPropertyValue.Text("入場"),
            UIPropertyValue.Position(UIPosition2.Pixels(4, 8)),
            UIPropertyValue.Key(new(UICollectionKeyKind.Text, 0, "alpha")),
            UIPropertyValue.Keys([
                new(UICollectionKeyKind.Text, 0, "a"),
                new(UICollectionKeyKind.Integer, 2, string.Empty),
            ]),
            UIPropertyValue.Ranges([new(0, 2, "kw"), new(3, 5, string.Empty)]),
            UIPropertyValue.Range(new(4, 1, string.Empty)),
        ];
        foreach (UIPropertyValue value in values)
        {
            UIPropertyValue read = RoundTrip(value);
            Assert.Equal(value.Kind, read.Kind);
            Assert.Equal(Encode(value).Record, Encode(read).Record);
            Assert.Equal(Encode(value).Arena, Encode(read).Arena);
        }
    }

    [Fact]
    public void MalformedPropertyAnswersAreRefused()
    {
        byte[] message = Answer(UIPropertyValue.Number(1));
        int record = Record(message);
        UIMessageBuilder.U32(message, record, UIAbi.UIPropertyValue.Vec4 + 1);
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(message));

        // Non-control property value kinds are refused on the control wire surface.
        message = Answer(UIPropertyValue.Number(1));
        UIMessageBuilder.U32(message, record, (uint)UIPropertyValueKind.Color);
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(message));

        message = Answer(UIPropertyValue.Number(1));
        message[record + 4] = 1;
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(message));

        // A number uses eight payload bytes; the rest must stay zero.
        message = Answer(UIPropertyValue.Number(1));
        message[record + UIAbi.UIPropertyValue.Payload + 8] = 1;
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(message));

        message = Answer(UIPropertyValue.Text("ok"));
        int text = (int)BinaryPrimitives.ReadUInt32LittleEndian(message.AsSpan(record + UIAbi.UIPropertyValue.Payload));
        message[text] = 0xff;
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(message));

        message = Answer(UIPropertyValue.Text("ok"));
        UIMessageBuilder.U32(message, record + UIAbi.UIPropertyValue.Payload, (uint)message.Length);
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(message));

        message = Answer(UIPropertyValue.Ranges([new(0, 2, "kw")]));
        int ranges = (int)
            BinaryPrimitives.ReadUInt32LittleEndian(message.AsSpan(record + UIAbi.UIPropertyValue.Payload));
        UIMessageBuilder.U32(message, ranges + UIAbi.UITextRange.@class, 8);
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(message));
    }
}
