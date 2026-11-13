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
        using var builder = new UiMessageBuilder();
        byte[] arguments = new byte[UiAbi.UiCommandTargetKeys.Size];
        UiMessageBuilder.U64(arguments, 0, 1);
        UiMessageBuilder.Element(arguments, UiAbi.UiCommandTargetKeys.element, new(9, 3));
        builder.Keys(arguments, UiAbi.UiCommandTargetKeys.keys, new[] {
            new UiCollectionKey(UiCollectionKeyKind.Integer, 0, string.Empty),
            new UiCollectionKey(UiCollectionKeyKind.Text, 0, string.Empty),
            new UiCollectionKey(UiCollectionKeyKind.Text, 0, "typed key"),
        });
        ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.TrySetSelectedKeys, arguments);
        var args = Arguments(message);
        int keys = (int)U32(args, UiAbi.UiCommandTargetKeys.keys);
        Assert.Equal(3u, U32(args, UiAbi.UiCommandTargetKeys.keys + 4));
        Assert.Equal((uint)UiCollectionKeyKind.Integer, U32(message, keys));
        Assert.Equal((uint)UiCollectionKeyKind.Text, U32(message, keys + UiAbi.UiCollectionKey.Size));
        Assert.Equal(0u, U32(message, keys + UiAbi.UiCollectionKey.Size + UiAbi.UiCollectionKey.text));
        int text = (int)U32(message, keys + 2 * UiAbi.UiCollectionKey.Size + UiAbi.UiCollectionKey.text);
        Assert.Equal("typed key", System.Text.Encoding.UTF8.GetString(message.Slice(text, 9)));
    }

    [Fact]
    public void BindingPayloadContainsItsDocumentInstanceAndFullKeyList()
    {
        using var builder = new UiMessageBuilder();
        byte[] args = new byte[UiAbi.UiCommandBindingValue.Size];
        UiMessageBuilder.U64(args, 0, 1);
        UiMessageBuilder.U64(args, UiAbi.UiCommandBindingValue.document_instance, 987);
        UiMessageBuilder.U32(args, UiAbi.UiCommandBindingValue.binding, UiBindingId.From("chosen").Value);
        builder.Value(args, UiAbi.UiCommandBindingValue.value, new UiValue.CollectionKeys(ImmutableArray.Create(new UiCollectionKey(UiCollectionKeyKind.Text, 0, "a"))));
        ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.TrySetBinding, args);
        var encoded = Arguments(message);
        Assert.Equal(987ul, BinaryPrimitives.ReadUInt64LittleEndian(encoded[UiAbi.UiCommandBindingValue.document_instance..]));
        Assert.Equal((uint)UiValueKind.CollectionKeys, U32(encoded, UiAbi.UiCommandBindingValue.value));
        Assert.Equal(UiAbi.Schema, U32(message, 0));
    }

    [Fact]
    public void CollectionParentUsesCanonicalOptionalTypedKey()
    {
        using var builder = new UiMessageBuilder();
        byte[] record = new byte[UiAbi.UiCollectionRecord.Size];
        builder.Record(record, 0, new UiCollectionRecord(new(UiCollectionKeyKind.Integer, 5, string.Empty), [], new(UiCollectionKeyKind.Integer, 0, string.Empty)));
        Assert.Equal(1u, U32(record, UiAbi.UiCollectionRecord.parent));
        Assert.Equal((uint)UiCollectionKeyKind.Integer, U32(record, UiAbi.UiCollectionRecord.parent + UiAbi.UiOptionCollectionKey.value));
    }

    [Fact]
    public void CompoundStyleRelocatesNestedStringsWithoutChangingItsOwnedArena()
    {
        var style = UiPropertyValue.AnimationNames(new string?[] { "pulse", null, "fade" });
        byte[] owned = style.Arena.ToArray();
        for (int padding = 1; padding < 17; padding++)
        {
            using var builder = new UiMessageBuilder();
            builder.Push(new byte[padding], 1);
            byte[] args = new byte[UiAbi.UiCommandTargetValue.Size];
            UiMessageBuilder.U64(args, 0, 1);
            builder.Style(args, UiAbi.UiCommandTargetValue.value, style);
            ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.TrySetStyle, args);
            int payload = UiAbi.UiCommandTargetValue.value + UiAbi.UiPropertyValue.Payload;
            int list = (int)U32(Arguments(message), payload);
            Assert.Equal(3u, U32(Arguments(message), payload + 4));
            Assert.Equal("pulse", ReadString(message, list));
            Assert.Equal(0u, U32(message, list + UiAbi.UiStringRef.Size));
            Assert.Equal("fade", ReadString(message, list + 2 * UiAbi.UiStringRef.Size));
            Assert.Equal(owned, style.Arena.ToArray());
        }
    }

    [Fact]
    public void PooledMessagesZeroHeadersAlignmentAndInactiveCommandBytes()
    {
        byte[] dirty = System.Buffers.ArrayPool<byte>.Shared.Rent(256);
        dirty.AsSpan().Fill(0xff);
        System.Buffers.ArrayPool<byte>.Shared.Return(dirty);

        using var builder = new UiMessageBuilder();
        Span<byte> args = stackalloc byte[UiAbi.UiCommandTargetText.Size];
        args.Clear();
        UiMessageBuilder.U64(args, 0, 1);
        UiMessageBuilder.Element(args, UiAbi.UiCommandTargetText.element, new(9, 3));
        builder.Text(args, UiAbi.UiCommandTargetText.text, "x");
        ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.TrySetText, args);
        int command = (int)U32(message, 32 + UiAbi.UiPresentationCommands.commands);
        Assert.Equal(new byte[4], message.Slice(28, 4).ToArray());
        Assert.Equal(new byte[8], message.Slice(32 + UiAbi.UiPresentationCommands.producing_frame, 8).ToArray());
        Assert.Equal(new byte[command - 49], message.Slice(49, command - 49).ToArray());
        Assert.Equal(new byte[UiAbi.UiPresentationCommand.Payload - 4], message.Slice(command + 4, UiAbi.UiPresentationCommand.Payload - 4).ToArray());
        Assert.Equal(args.ToArray(), Arguments(message)[..args.Length].ToArray());
        Assert.Equal(new byte[Arguments(message).Length - args.Length], Arguments(message)[args.Length..].ToArray());
    }

    [Fact]
    public void ArenaGrowthPreservesUtf8AndNestedStyleReferences()
    {
        using var builder = new UiMessageBuilder();
        string text = new string('界', 4096) + " status";
        Span<byte> reference = stackalloc byte[UiAbi.UiStringRef.Size];
        builder.Text(reference, 0, text);
        var style = UiPropertyValue.AnimationNames(new string?[] { "pulse", null, new string('a', 4096) });
        Span<byte> args = stackalloc byte[UiAbi.UiCommandTargetValue.Size];
        args.Clear();
        UiMessageBuilder.U64(args, 0, 1);
        builder.Style(args, UiAbi.UiCommandTargetValue.value, style);
        ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.TrySetStyle, args);
        Assert.Equal(text, System.Text.Encoding.UTF8.GetString(message.Slice((int)U32(reference, 0), (int)U32(reference, 4))));
        int list = (int)U32(Arguments(message), UiAbi.UiCommandTargetValue.value + UiAbi.UiPropertyValue.Payload);
        Assert.Equal("pulse", ReadString(message, list));
        Assert.Equal(new string('a', 4096), ReadString(message, list + 2 * UiAbi.UiStringRef.Size));

        using var nested = new UiMessageBuilder();
        nested.Push(new byte[message.Length * 2], 8);
        Assert.Equal("pulse", ReadString(message, list));
    }

    private static string ReadString(ReadOnlySpan<byte> message, int reference) =>
        System.Text.Encoding.UTF8.GetString(message.Slice((int)U32(message, reference), (int)U32(message, reference + 4)));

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

    private static ReadOnlySpan<byte> Arguments(ReadOnlySpan<byte> message)
    {
        int commands = (int)U32(message, 32 + UiAbi.UiPresentationCommands.commands);
        return message[(commands + UiAbi.UiPresentationCommand.Payload)..];
    }
    private static uint U32(ReadOnlySpan<byte> bytes, int offset) => BinaryPrimitives.ReadUInt32LittleEndian(bytes[offset..]);
}
