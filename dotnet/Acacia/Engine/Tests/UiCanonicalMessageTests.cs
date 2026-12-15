using System.Buffers.Binary;
using System.Collections.Immutable;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UiCanonicalMessageTests
{
    [Fact]
    public void SelectedKeysKeepIntegerZeroAndEmptyTextDistinct()
    {
        using var builder = new UiMessageBuilder();
        byte[] arguments = new byte[UiAbi.UiCommandTargetValue.Size];
        UiMessageBuilder.U64(arguments, 0, 1);
        UiMessageBuilder.Element(arguments, UiAbi.UiCommandTargetValue.element, new(9, 3));
        UiMessageBuilder.U32(arguments, UiAbi.UiCommandTargetValue.property, (uint)UiPropertyId.SelectedKeys);
        builder.ControlProperty(arguments, UiAbi.UiCommandTargetValue.value, UiPropertyValue.Keys(new[] {
            new UiCollectionKey(UiCollectionKeyKind.Integer, 0, string.Empty),
            new UiCollectionKey(UiCollectionKeyKind.Text, 0, string.Empty),
            new UiCollectionKey(UiCollectionKeyKind.Text, 0, "typed key"),
        }));
        ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.WriteControlProperty, arguments);
        var args = Arguments(message);
        int list = UiAbi.UiCommandTargetValue.value + UiAbi.UiPropertyValue.Payload;
        int keys = (int)U32(args, list);
        Assert.Equal(3u, U32(args, list + 4));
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
    public void CompoundControlValueRelocatesNestedStringsWithoutChangingItsOwnedArena()
    {
        var ranges = UiPropertyValue.Ranges(new UiTextRange[] {
            new(0, 4, "keyword"),
            new(4, 6, string.Empty),
            new(6, 10, "string"),
        });
        byte[] owned = ranges.Arena.ToArray();
        for (int padding = 1; padding < 17; padding++)
        {
            using var builder = new UiMessageBuilder();
            builder.Push(new byte[padding], 1);
            byte[] args = new byte[UiAbi.UiCommandTargetValue.Size];
            UiMessageBuilder.U64(args, 0, 1);
            builder.ControlProperty(args, UiAbi.UiCommandTargetValue.value, ranges);
            ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.WriteControlProperty, args);
            int payload = UiAbi.UiCommandTargetValue.value + UiAbi.UiPropertyValue.Payload;
            int list = (int)U32(Arguments(message), payload);
            Assert.Equal(3u, U32(Arguments(message), payload + 4));
            Assert.Equal("keyword", ReadString(message, list + UiAbi.UiRange.@class));
            Assert.Equal(0u, U32(message, list + UiAbi.UiRange.Size + UiAbi.UiRange.@class));
            Assert.Equal("string", ReadString(message, list + 2 * UiAbi.UiRange.Size + UiAbi.UiRange.@class));
            Assert.Equal(owned, ranges.Arena.ToArray());
        }
    }

    [Fact]
    public void PooledMessagesZeroHeadersAlignmentAndInactiveCommandBytes()
    {
        byte[] dirty = System.Buffers.ArrayPool<byte>.Shared.Rent(256);
        dirty.AsSpan().Fill(0xff);
        System.Buffers.ArrayPool<byte>.Shared.Return(dirty);

        using var builder = new UiMessageBuilder();
        Span<byte> args = stackalloc byte[UiAbi.UiCommandTargetClass.Size];
        args.Clear();
        UiMessageBuilder.U64(args, 0, 1);
        UiMessageBuilder.Element(args, UiAbi.UiCommandTargetClass.element, new(9, 3));
        builder.Text(args, UiAbi.UiCommandTargetClass.@class, "x");
        UiMessageBuilder.U32(args, UiAbi.UiCommandTargetClass.enabled, 1);
        ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.TrySetClass, args);
        int command = (int)U32(message, 32 + UiAbi.UiPresentationCommands.commands);
        Assert.Equal(new byte[4], message.Slice(28, 4).ToArray());
        Assert.Equal(new byte[8], message.Slice(32 + UiAbi.UiPresentationCommands.producing_frame, 8).ToArray());
        Assert.Equal(new byte[command - 49], message.Slice(49, command - 49).ToArray());
        Assert.Equal(new byte[UiAbi.UiPresentationCommand.Payload - 4], message.Slice(command + 4, UiAbi.UiPresentationCommand.Payload - 4).ToArray());
        Assert.Equal(args.ToArray(), Arguments(message)[..args.Length].ToArray());
        Assert.Equal(new byte[Arguments(message).Length - args.Length], Arguments(message)[args.Length..].ToArray());
    }

    [Fact]
    public void ArenaGrowthPreservesUtf8AndNestedControlReferences()
    {
        using var builder = new UiMessageBuilder();
        string text = new string('界', 4096) + " status";
        Span<byte> reference = stackalloc byte[UiAbi.UiStringRef.Size];
        builder.Text(reference, 0, text);
        var ranges = UiPropertyValue.Ranges(new UiTextRange[] {
            new(0, 5, "keyword"),
            new(5, 6, string.Empty),
            new(6, 4102, new string('a', 4096)),
        });
        Span<byte> args = stackalloc byte[UiAbi.UiCommandTargetValue.Size];
        args.Clear();
        UiMessageBuilder.U64(args, 0, 1);
        builder.ControlProperty(args, UiAbi.UiCommandTargetValue.value, ranges);
        ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.WriteControlProperty, args);
        Assert.Equal(text, System.Text.Encoding.UTF8.GetString(message.Slice((int)U32(reference, 0), (int)U32(reference, 4))));
        int list = (int)U32(Arguments(message), UiAbi.UiCommandTargetValue.value + UiAbi.UiPropertyValue.Payload);
        Assert.Equal("keyword", ReadString(message, list + UiAbi.UiRange.@class));
        Assert.Equal(new string('a', 4096), ReadString(message, list + 2 * UiAbi.UiRange.Size + UiAbi.UiRange.@class));

        using var nested = new UiMessageBuilder();
        nested.Push(new byte[message.Length * 2], 8);
        Assert.Equal("keyword", ReadString(message, list + UiAbi.UiRange.@class));
    }

    private static string ReadString(ReadOnlySpan<byte> message, int reference) =>
        ReadString(message, reference, message);

    private static string ReadString(ReadOnlySpan<byte> record, int reference, ReadOnlySpan<byte> message) =>
        System.Text.Encoding.UTF8.GetString(message.Slice((int)U32(record, reference), (int)U32(record, reference + 4)));

    [Fact]
    public void DrawItemsCarryTheirKindPlacementColoursAndText()
    {
        using var builder = new UiMessageBuilder();
        int size = UiAbi.UiDrawRecord.Size;
        byte[] records = new byte[2 * size];
        UiDrawItem.Path("M 0 0 L 4 4", new(1, 2), new(0, 1, 0, 1), new(1, 0, 0, 1), 2, UiFillRule.EvenOdd)
            .Write(builder, records, 0);
        UiDrawItem.Text("hi", new(3, 4), 12, Color.White, 40).Write(builder, records, size);
        Assert.Equal((uint)UiDrawKind.Path, U32(records, UiAbi.UiDrawRecord.kind));
        Assert.Equal((uint)UiFillRule.EvenOdd, U32(records, UiAbi.UiDrawRecord.fill_rule));
        Assert.Equal(2f, F32(records, UiAbi.UiDrawRecord.bounds + 4));
        Assert.Equal(1f, F32(records, UiAbi.UiDrawRecord.fill + 4));
        Assert.Equal(1f, F32(records, UiAbi.UiDrawRecord.stroke));
        Assert.Equal(2f, F32(records, UiAbi.UiDrawRecord.stroke_width));
        Assert.Equal((uint)UiDrawKind.Text, U32(records, size + UiAbi.UiDrawRecord.kind));
        Assert.Equal(40f, F32(records, size + UiAbi.UiDrawRecord.bounds + 8));
        Assert.Equal(12f, F32(records, size + UiAbi.UiDrawRecord.font_size));
        ReadOnlySpan<byte> message = builder.Finish(
            UiAbi.UiPresentationCommand.ReplaceDrawList, new byte[UiAbi.UiCommandDrawList.Size]);
        int text = size + UiAbi.UiDrawRecord.data;
        Assert.Equal("hi", System.Text.Encoding.UTF8.GetString(
            message.Slice((int)U32(records, text), (int)U32(records, text + 4))));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            UiDrawItem.Rect(new(float.NaN, 0, 1, 1), Color.White).Write(builder, records, 0));
    }

    [Fact]
    public void DirectResultRejectsInactivePayloadBytes()
    {
        byte[] message = ResultMessage(UiAbi.UiCommandResultValue.Boolean);
        int payload = 40 + UiAbi.UiCommandResult.value + UiAbi.UiCommandResultValue.Payload;
        UiMessageBuilder.U32(message, payload, 1);
        Assert.True(UiWire.DecodeResult(message).Boolean);
        message[payload + 4] = 1;
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));
    }

    [Fact]
    public void FindAllCarriesItsDocumentInstanceAndSelectorText()
    {
        using var builder = new UiMessageBuilder();
        byte[] args = new byte[UiAbi.UiCommandFindAll.Size];
        UiMessageBuilder.U64(args, 0, 1);
        UiMessageBuilder.U64(args, UiAbi.UiCommandFindAll.document_instance, 654);
        builder.Text(args, UiAbi.UiCommandFindAll.selector, ".row > label");
        ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.FindAll, args);
        int command = (int)U32(message, 32 + UiAbi.UiPresentationCommands.commands);
        Assert.Equal(UiAbi.UiPresentationCommand.FindAll, U32(message, command));
        var encoded = Arguments(message);
        Assert.Equal(654ul, BinaryPrimitives.ReadUInt64LittleEndian(encoded[UiAbi.UiCommandFindAll.document_instance..]));
        Assert.Equal(".row > label", ReadString(encoded, UiAbi.UiCommandFindAll.selector, message));
    }

    [Fact]
    public void AddEventListenerCarriesItsIdentityAndOptions()
    {
        using var builder = new UiMessageBuilder();
        byte[] args = new byte[UiAbi.UiCommandListener.Size];
        UiMessageBuilder.U64(args, UiAbi.UiCommandListener.command, 1);
        UiMessageBuilder.Element(args, UiAbi.UiCommandListener.element, new UiElementId(12, 3));
        UiMessageBuilder.U64(args, UiAbi.UiCommandListener.listener, 17);
        UiMessageBuilder.U32(args, UiAbi.UiCommandListener.@event, (uint)UiEventId.Key);
        UiMessageBuilder.U32(args, UiAbi.UiCommandListener.phase, (uint)UiEventPhase.Start);
        UiMessageBuilder.U32(args, UiAbi.UiCommandListener.host, UiAbi.UiListenerHostKind.Managed);
        UiMessageBuilder.U32(args, UiAbi.UiCommandListener.options + UiAbi.UiListenerOptions.once, 1);
        ReadOnlySpan<byte> message = builder.Finish(UiAbi.UiPresentationCommand.AddEventListener, args);
        int command = (int)U32(message, 32 + UiAbi.UiPresentationCommands.commands);
        Assert.Equal(UiAbi.UiPresentationCommand.AddEventListener, U32(message, command));
        var encoded = Arguments(message);
        Assert.Equal(17UL, BinaryPrimitives.ReadUInt64LittleEndian(encoded[UiAbi.UiCommandListener.listener..]));
        Assert.Equal(1U, U32(encoded, UiAbi.UiCommandListener.options + UiAbi.UiListenerOptions.once));
    }

    [Fact]
    public void DirectResultDecodesEngineMintedListenerIdAndRejectsDirtyTail()
    {
        byte[] message = ResultMessage(UiAbi.UiCommandResultValue.Listener);
        int payload = 40 + UiAbi.UiCommandResult.value + UiAbi.UiCommandResultValue.Payload;
        ulong generational = (2UL << 32) | 5UL;
        UiMessageBuilder.U64(message, payload, generational);
        UiWire.Result answer = UiWire.DecodeResult(message);
        Assert.True(answer.Success);
        Assert.Equal(new UiListenerId(generational), answer.Listener);

        message[payload + 8] = 1;
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(message));
    }

    [Fact]
    public void UiListenerIdIsOpaqueWithPublicValueGetterOnly()
    {
        var type = typeof(UiListenerId);
        const System.Reflection.BindingFlags PublicInstance =
            System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance;
        Assert.Empty(type.GetConstructors(PublicInstance));

        var valueProp = Assert.Single(type.GetProperties(PublicInstance));
        Assert.Equal("Value", valueProp.Name);
        Assert.NotNull(valueProp.GetGetMethod());
        Assert.Null(valueProp.GetSetMethod());
        Assert.Equal(42UL, new UiListenerId(42UL).Value);
    }

    [Fact]
    public void DirectResultReadsAnElementListInDocumentOrder()
    {
        byte[] message = ElementsMessage(new UiElementId(9, 2), new UiElementId(5, 1));
        UiWire.Result answer = UiWire.DecodeResult(message);
        Assert.True(answer.Success);
        Assert.Equal(new[] { new UiElementId(9, 2), new UiElementId(5, 1) }, answer.Elements);

        Assert.Empty(UiWire.DecodeResult(ElementsMessage()).Elements);
    }

    [Fact]
    public void DirectResultRejectsAnElementListItCannotTrust()
    {
        byte[] reserved = ElementsMessage(new UiElementId(9, 2));
        UiMessageBuilder.U32(reserved, 40 + UiAbi.UiCommandResult.Size + UiAbi.UiElementId.reserved, 1);
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(reserved));

        byte[] outside = ElementsMessage(new UiElementId(9, 2));
        UiMessageBuilder.U32(outside, ElementsReference + UiAbi.UiSliceRef.count, 2);
        Assert.Throws<InvalidDataException>(() => UiWire.DecodeResult(outside));
    }

    /// <summary>Where the element list reference sits in an elements answer.</summary>
    private const int ElementsReference = 40 + UiAbi.UiCommandResult.value + UiAbi.UiCommandResultValue.Payload;

    /// <summary>
    /// A served answer carrying <paramref name="elements"/>, written into the
    /// arena right after the result record.
    /// </summary>
    private static byte[] ElementsMessage(params UiElementId[] elements)
    {
        int list = 40 + UiAbi.UiCommandResult.Size;
        byte[] message = ResultMessage(UiAbi.UiCommandResultValue.Elements, elements.Length * UiAbi.UiElementId.Size);
        for (int index = 0; index < elements.Length; index++)
            UiMessageBuilder.Element(message, list + index * UiAbi.UiElementId.Size, elements[index]);
        UiMessageBuilder.U32(message, ElementsReference + UiAbi.UiSliceRef.offset, elements.Length == 0 ? 0 : (uint)list);
        UiMessageBuilder.U32(message, ElementsReference + UiAbi.UiSliceRef.count, (uint)elements.Length);
        return message;
    }

    private static byte[] ResultMessage(uint kind, int tail = 0)
    {
        byte[] message = new byte[40 + UiAbi.UiCommandResult.Size + tail];
        UiMessageBuilder.U32(message, 0, UiAbi.Schema);
        UiMessageBuilder.U32(message, 4, UiAbi.UiMessageRootKind.DirectResult);
        UiMessageBuilder.U32(message, 8, (uint)message.Length);
        UiMessageBuilder.U32(message, 12, 32);
        UiMessageBuilder.U32(message, 16, (uint)UiAbi.UiDirectResult.Size);
        UiMessageBuilder.U32(message, 20, 40);
        UiMessageBuilder.U32(message, 24, (uint)(UiAbi.UiCommandResult.Size + tail));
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
    private static float F32(ReadOnlySpan<byte> bytes, int offset) => BinaryPrimitives.ReadSingleLittleEndian(bytes[offset..]);
}
