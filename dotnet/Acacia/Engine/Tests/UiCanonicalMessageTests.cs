using System.Buffers.Binary;
using System.Collections.Immutable;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UiCanonicalMessageTests
{
    [Fact]
    public void SelectedKeysKeepIntegerZeroAndEmptyTextDistinct()
    {
        var builder = new UiMessageBuilder();
        byte[] arguments = new byte[UiAbi.UiCommandTargetKeys.Size];
        UiMessageBuilder.U64(arguments, 0, 1);
        UiMessageBuilder.Element(arguments, UiAbi.UiCommandTargetKeys.element, new(9, 3));
        builder.Keys(arguments, UiAbi.UiCommandTargetKeys.keys, new[] {
            new UiCollectionKey(UiCollectionKeyKind.Integer, 0, string.Empty),
            new UiCollectionKey(UiCollectionKeyKind.Text, 0, string.Empty),
            new UiCollectionKey(UiCollectionKeyKind.Text, 0, "typed key"),
        });
        byte[] message = builder.Finish(UiAbi.UiPresentationCommand.TrySetSelectedKeys, arguments);
        var args = Arguments(message);
        int keys = (int)U32(args, UiAbi.UiCommandTargetKeys.keys);
        Assert.Equal(3u, U32(args, UiAbi.UiCommandTargetKeys.keys + 4));
        Assert.Equal((uint)UiCollectionKeyKind.Integer, U32(message, keys));
        Assert.Equal((uint)UiCollectionKeyKind.Text, U32(message, keys + UiAbi.UiCollectionKey.Size));
        Assert.Equal(0u, U32(message, keys + UiAbi.UiCollectionKey.Size + UiAbi.UiCollectionKey.text));
        int text = (int)U32(message, keys + 2 * UiAbi.UiCollectionKey.Size + UiAbi.UiCollectionKey.text);
        Assert.Equal("typed key", System.Text.Encoding.UTF8.GetString(message, text, 9));
    }

    [Fact]
    public void BindingPayloadContainsItsDocumentInstanceAndFullKeyList()
    {
        var builder = new UiMessageBuilder();
        byte[] args = new byte[UiAbi.UiCommandBindingValue.Size];
        UiMessageBuilder.U64(args, 0, 1);
        UiMessageBuilder.U64(args, UiAbi.UiCommandBindingValue.document_instance, 987);
        UiMessageBuilder.U32(args, UiAbi.UiCommandBindingValue.binding, UiBindingId.From("chosen").Value);
        builder.Value(args, UiAbi.UiCommandBindingValue.value, new UiValue.CollectionKeys(ImmutableArray.Create(new UiCollectionKey(UiCollectionKeyKind.Text, 0, "a"))));
        byte[] message = builder.Finish(UiAbi.UiPresentationCommand.TrySetBinding, args);
        var encoded = Arguments(message);
        Assert.Equal(987ul, BinaryPrimitives.ReadUInt64LittleEndian(encoded[UiAbi.UiCommandBindingValue.document_instance..]));
        Assert.Equal((uint)UiValueKind.CollectionKeys, U32(encoded, UiAbi.UiCommandBindingValue.value));
        Assert.Equal(UiAbi.Schema, U32(message, 0));
    }

    [Fact]
    public void CollectionParentUsesCanonicalOptionalTypedKey()
    {
        var builder = new UiMessageBuilder();
        byte[] record = new byte[UiAbi.UiCollectionRecord.Size];
        builder.Record(record, 0, new UiCollectionRecord(new(UiCollectionKeyKind.Integer, 5, string.Empty), [], new(UiCollectionKeyKind.Integer, 0, string.Empty)));
        Assert.Equal(1u, U32(record, UiAbi.UiCollectionRecord.parent));
        Assert.Equal((uint)UiCollectionKeyKind.Integer, U32(record, UiAbi.UiCollectionRecord.parent + UiAbi.UiOptionCollectionKey.value));
    }

    [Fact]
    public void CompoundStyleRelocatesNestedStringsWithoutChangingItsOwnedArena()
    {
        var style = UiStyleValue.AnimationNames(new string?[] { "pulse", null, "fade" });
        byte[] owned = style.Arena.ToArray();
        for (int padding = 1; padding < 17; padding++)
        {
            var builder = new UiMessageBuilder();
            builder.Push(new byte[padding], 1);
            byte[] args = new byte[UiAbi.UiCommandTargetStyle.Size];
            UiMessageBuilder.U64(args, 0, 1);
            builder.Style(args, UiAbi.UiCommandTargetStyle.value, style);
            byte[] message = builder.Finish(UiAbi.UiPresentationCommand.TrySetStyle, args);
            int payload = UiAbi.UiCommandTargetStyle.value + UiAbi.UiStyleValue.Payload;
            int list = (int)U32(Arguments(message), payload);
            Assert.Equal(3u, U32(Arguments(message), payload + 4));
            Assert.Equal("pulse", ReadString(message, list));
            Assert.Equal(0u, U32(message, list + UiAbi.UiStringRef.Size));
            Assert.Equal("fade", ReadString(message, list + 2 * UiAbi.UiStringRef.Size));
            Assert.Equal(owned, style.Arena.ToArray());
        }
    }

    private static string ReadString(byte[] message, int reference) =>
        System.Text.Encoding.UTF8.GetString(message, (int)U32(message, reference), (int)U32(message, reference + 4));

    [Fact]
    public void DirectResultRejectsInactivePayloadBytesAndNegativeRectExtents()
    {
        byte[] message = ResultMessage(UiAbi.UiCommandResultValue.Boolean);
        int payload = 40 + UiAbi.UiCommandResult.value + UiAbi.UiCommandResultValue.Payload;
        UiMessageBuilder.U32(message, payload, 1);
        Assert.True(UiWire.DecodeResult(message).Boolean);
        message[payload + 4] = 1;
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));

        message = ResultMessage(UiAbi.UiCommandResultValue.Rect);
        UiMessageBuilder.F32(message, payload + UiAbi.UiElementRect.width, -1);
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));
    }

    private static byte[] ResultMessage(uint kind)
    {
        byte[] message = new byte[40 + UiAbi.UiCommandResult.Size];
        UiMessageBuilder.U32(message, 0, UiAbi.Schema);
        UiMessageBuilder.U32(message, 4, UiAbi.UiMessageRootKind.DirectResult);
        UiMessageBuilder.U32(message, 8, (uint)message.Length);
        UiMessageBuilder.U32(message, 12, 32);
        UiMessageBuilder.U32(message, 16, (uint)UiAbi.UiDirectResult.Size);
        UiMessageBuilder.U32(message, 20, 40);
        UiMessageBuilder.U32(message, 24, (uint)UiAbi.UiCommandResult.Size);
        UiMessageBuilder.U32(message, 32, 40);
        UiMessageBuilder.U32(message, 36, 1);
        UiMessageBuilder.U64(message, 40 + UiAbi.UiCommandResult.command, 1);
        UiMessageBuilder.U32(message, 40 + UiAbi.UiCommandResult.value, kind);
        return message;
    }

    private static ReadOnlySpan<byte> Arguments(byte[] message)
    {
        int commands = (int)U32(message, 32 + UiAbi.UiPresentationCommands.commands);
        return message.AsSpan(commands + UiAbi.UiPresentationCommand.Payload);
    }
    private static uint U32(ReadOnlySpan<byte> bytes, int offset) => BinaryPrimitives.ReadUInt32LittleEndian(bytes[offset..]);
}
