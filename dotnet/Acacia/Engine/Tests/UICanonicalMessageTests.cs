using System.Buffers.Binary;
using System.Collections.Immutable;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UICanonicalMessageTests
{
    [Fact]
    public void SelectedKeysKeepIntegerZeroAndEmptyTextDistinct()
    {
        using var builder = new UIMessageBuilder();
        byte[] arguments = new byte[UIAbi.UICommandTargetValue.Size];
        UIMessageBuilder.U64(arguments, 0, 1);
        UIMessageBuilder.Element(arguments, UIAbi.UICommandTargetValue.element, new(9, 3));
        UIMessageBuilder.U32(arguments, UIAbi.UICommandTargetValue.property, (uint)UIPropertyId.SelectedKeys);
        builder.ControlProperty(
            arguments,
            UIAbi.UICommandTargetValue.value,
            UIPropertyValue.Keys(
                new[]
                {
                    new UICollectionKey(UICollectionKeyKind.Integer, 0, string.Empty),
                    new UICollectionKey(UICollectionKeyKind.Text, 0, string.Empty),
                    new UICollectionKey(UICollectionKeyKind.Text, 0, "typed key"),
                }
            )
        );
        ReadOnlySpan<byte> message = builder.Finish(UIAbi.UIPresentationCommand.WriteControlProperty, arguments);
        var args = Arguments(message);
        int list = UIAbi.UICommandTargetValue.value + UIAbi.UIPropertyValue.Payload;
        int keys = (int)U32(args, list);
        Assert.Equal(3u, U32(args, list + 4));
        Assert.Equal((uint)UICollectionKeyKind.Integer, U32(message, keys));
        Assert.Equal((uint)UICollectionKeyKind.Text, U32(message, keys + UIAbi.UICollectionKey.Size));
        Assert.Equal(0u, U32(message, keys + UIAbi.UICollectionKey.Size + UIAbi.UICollectionKey.text));
        int text = (int)U32(message, keys + 2 * UIAbi.UICollectionKey.Size + UIAbi.UICollectionKey.text);
        Assert.Equal("typed key", System.Text.Encoding.UTF8.GetString(message.Slice(text, 9)));
    }

    [Fact]
    public void BindingPayloadContainsItsDocumentInstanceAndFullKeyList()
    {
        using var builder = new UIMessageBuilder();
        byte[] args = new byte[UIAbi.UICommandBindingValue.Size];
        UIMessageBuilder.U64(args, 0, 1);
        UIMessageBuilder.U64(args, UIAbi.UICommandBindingValue.document_instance, 987);
        UIMessageBuilder.U32(args, UIAbi.UICommandBindingValue.binding, UIBindingId.FromName("chosen").Value);
        builder.Value(
            args,
            UIAbi.UICommandBindingValue.value,
            new UIValue.CollectionKeys(ImmutableArray.Create(new UICollectionKey(UICollectionKeyKind.Text, 0, "a")))
        );
        ReadOnlySpan<byte> message = builder.Finish(UIAbi.UIPresentationCommand.TrySetBinding, args);
        var encoded = Arguments(message);
        Assert.Equal(
            987ul,
            BinaryPrimitives.ReadUInt64LittleEndian(encoded[UIAbi.UICommandBindingValue.document_instance..])
        );
        Assert.Equal((uint)UIValueKind.CollectionKeys, U32(encoded, UIAbi.UICommandBindingValue.value));
        Assert.Equal(UIAbi.Schema, U32(message, 0));
    }

    [Fact]
    public void CollectionParentUsesCanonicalOptionalTypedKey()
    {
        using var builder = new UIMessageBuilder();
        byte[] record = new byte[UIAbi.UICollectionRecord.Size];
        builder.Record(
            record,
            0,
            new UICollectionRecord(
                new(UICollectionKeyKind.Integer, 5, string.Empty),
                [],
                new(UICollectionKeyKind.Integer, 0, string.Empty)
            )
        );
        Assert.Equal(1u, U32(record, UIAbi.UICollectionRecord.parent));
        Assert.Equal(
            (uint)UICollectionKeyKind.Integer,
            U32(record, UIAbi.UICollectionRecord.parent + UIAbi.UIOptionCollectionKey.value)
        );
    }

    [Fact]
    public void CompoundControlValueRelocatesNestedStringsWithoutChangingItsOwnedArena()
    {
        var ranges = UIPropertyValue.Ranges(
            new UITextRange[] { new(0, 4, "keyword"), new(4, 6, string.Empty), new(6, 10, "string") }
        );
        byte[] owned = ranges.Arena.ToArray();
        for (int padding = 1; padding < 17; padding++)
        {
            using var builder = new UIMessageBuilder();
            builder.Push(new byte[padding], 1);
            byte[] args = new byte[UIAbi.UICommandTargetValue.Size];
            UIMessageBuilder.U64(args, 0, 1);
            builder.ControlProperty(args, UIAbi.UICommandTargetValue.value, ranges);
            ReadOnlySpan<byte> message = builder.Finish(UIAbi.UIPresentationCommand.WriteControlProperty, args);
            int payload = UIAbi.UICommandTargetValue.value + UIAbi.UIPropertyValue.Payload;
            int list = (int)U32(Arguments(message), payload);
            Assert.Equal(3u, U32(Arguments(message), payload + 4));
            Assert.Equal("keyword", ReadString(message, list + UIAbi.UITextRange.@class));
            Assert.Equal(0u, U32(message, list + UIAbi.UITextRange.Size + UIAbi.UITextRange.@class));
            Assert.Equal("string", ReadString(message, list + 2 * UIAbi.UITextRange.Size + UIAbi.UITextRange.@class));
            Assert.Equal(owned, ranges.Arena.ToArray());
        }
    }

    [Fact]
    public void PooledMessagesZeroHeadersAlignmentAndInactiveCommandBytes()
    {
        byte[] dirty = System.Buffers.ArrayPool<byte>.Shared.Rent(256);
        dirty.AsSpan().Fill(0xff);
        System.Buffers.ArrayPool<byte>.Shared.Return(dirty);

        using var builder = new UIMessageBuilder();
        Span<byte> args = stackalloc byte[UIAbi.UICommandTargetClass.Size];
        args.Clear();
        UIMessageBuilder.U64(args, 0, 1);
        UIMessageBuilder.Element(args, UIAbi.UICommandTargetClass.element, new(9, 3));
        builder.Text(args, UIAbi.UICommandTargetClass.@class, "x");
        UIMessageBuilder.U32(args, UIAbi.UICommandTargetClass.enabled, 1);
        ReadOnlySpan<byte> message = builder.Finish(UIAbi.UIPresentationCommand.TrySetClass, args);
        int command = (int)U32(message, 32 + UIAbi.UIPresentationCommands.commands);
        Assert.Equal(new byte[4], message.Slice(28, 4).ToArray());
        Assert.Equal(new byte[8], message.Slice(32 + UIAbi.UIPresentationCommands.producing_frame, 8).ToArray());
        Assert.Equal(new byte[command - 49], message.Slice(49, command - 49).ToArray());
        Assert.Equal(
            new byte[UIAbi.UIPresentationCommand.Payload - 4],
            message.Slice(command + 4, UIAbi.UIPresentationCommand.Payload - 4).ToArray()
        );
        Assert.Equal(args.ToArray(), Arguments(message)[..args.Length].ToArray());
        Assert.Equal(new byte[Arguments(message).Length - args.Length], Arguments(message)[args.Length..].ToArray());
    }

    [Fact]
    public void ArenaGrowthPreservesUtf8AndNestedControlReferences()
    {
        using var builder = new UIMessageBuilder();
        string text = new string('界', 4096) + " status";
        Span<byte> reference = stackalloc byte[UIAbi.UIStringRef.Size];
        builder.Text(reference, 0, text);
        var ranges = UIPropertyValue.Ranges(
            new UITextRange[] { new(0, 5, "keyword"), new(5, 6, string.Empty), new(6, 4102, new string('a', 4096)) }
        );
        Span<byte> args = stackalloc byte[UIAbi.UICommandTargetValue.Size];
        args.Clear();
        UIMessageBuilder.U64(args, 0, 1);
        builder.ControlProperty(args, UIAbi.UICommandTargetValue.value, ranges);
        ReadOnlySpan<byte> message = builder.Finish(UIAbi.UIPresentationCommand.WriteControlProperty, args);
        Assert.Equal(
            text,
            System.Text.Encoding.UTF8.GetString(message.Slice((int)U32(reference, 0), (int)U32(reference, 4)))
        );
        int list = (int)U32(Arguments(message), UIAbi.UICommandTargetValue.value + UIAbi.UIPropertyValue.Payload);
        Assert.Equal("keyword", ReadString(message, list + UIAbi.UITextRange.@class));
        Assert.Equal(
            new string('a', 4096),
            ReadString(message, list + 2 * UIAbi.UITextRange.Size + UIAbi.UITextRange.@class)
        );

        using var nested = new UIMessageBuilder();
        nested.Push(new byte[message.Length * 2], 8);
        Assert.Equal("keyword", ReadString(message, list + UIAbi.UITextRange.@class));
    }

    private static string ReadString(ReadOnlySpan<byte> message, int reference) =>
        ReadString(message, reference, message);

    private static string ReadString(ReadOnlySpan<byte> record, int reference, ReadOnlySpan<byte> message) =>
        System.Text.Encoding.UTF8.GetString(
            message.Slice((int)U32(record, reference), (int)U32(record, reference + 4))
        );

    [Fact]
    public void DrawItemsCarryTheirKindPlacementColoursAndText()
    {
        using var builder = new UIMessageBuilder();
        int size = UIAbi.UIDrawRecord.Size;
        byte[] records = new byte[2 * size];
        UIDrawItem
            .Path("M 0 0 L 4 4", new(1, 2), new(0, 1, 0, 1), new(1, 0, 0, 1), 2, UIFillRule.EvenOdd)
            .Write(builder, records, 0);
        UIDrawItem.Text("hi", new(3, 4), 12, Color.White, 40).Write(builder, records, size);
        Assert.Equal((uint)UIDrawKind.Path, U32(records, UIAbi.UIDrawRecord.kind));
        Assert.Equal((uint)UIFillRule.EvenOdd, U32(records, UIAbi.UIDrawRecord.fill_rule));
        Assert.Equal(2f, F32(records, UIAbi.UIDrawRecord.bounds + 4));
        Assert.Equal(1f, F32(records, UIAbi.UIDrawRecord.fill + 4));
        Assert.Equal(1f, F32(records, UIAbi.UIDrawRecord.stroke));
        Assert.Equal(2f, F32(records, UIAbi.UIDrawRecord.stroke_width));
        Assert.Equal((uint)UIDrawKind.Text, U32(records, size + UIAbi.UIDrawRecord.kind));
        Assert.Equal(40f, F32(records, size + UIAbi.UIDrawRecord.bounds + 8));
        Assert.Equal(12f, F32(records, size + UIAbi.UIDrawRecord.font_size));
        ReadOnlySpan<byte> message = builder.Finish(
            UIAbi.UIPresentationCommand.ReplaceDrawList,
            new byte[UIAbi.UICommandDrawList.Size]
        );
        int text = size + UIAbi.UIDrawRecord.data;
        Assert.Equal(
            "hi",
            System.Text.Encoding.UTF8.GetString(message.Slice((int)U32(records, text), (int)U32(records, text + 4)))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            UIDrawItem.Rect(new(float.NaN, 0, 1, 1), Color.White).Write(builder, records, 0)
        );
    }

    [Fact]
    public void DirectResultRejectsInactivePayloadBytes()
    {
        byte[] message = ResultMessage(UIAbi.UICommandResultValue.Boolean);
        int payload = 40 + UIAbi.UICommandResult.value + UIAbi.UICommandResultValue.Payload;
        UIMessageBuilder.U32(message, payload, 1);
        Assert.True(UIWire.DecodeResult(message).Boolean);
        message[payload + 4] = 1;
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(message));
    }

    [Fact]
    public void FindAllCarriesItsDocumentInstanceAndSelectorText()
    {
        using var builder = new UIMessageBuilder();
        byte[] args = new byte[UIAbi.UICommandFindAll.Size];
        UIMessageBuilder.U64(args, 0, 1);
        UIMessageBuilder.U64(args, UIAbi.UICommandFindAll.document_instance, 654);
        builder.Text(args, UIAbi.UICommandFindAll.selector, ".row > label");
        ReadOnlySpan<byte> message = builder.Finish(UIAbi.UIPresentationCommand.FindAll, args);
        int command = (int)U32(message, 32 + UIAbi.UIPresentationCommands.commands);
        Assert.Equal(UIAbi.UIPresentationCommand.FindAll, U32(message, command));
        var encoded = Arguments(message);
        Assert.Equal(
            654ul,
            BinaryPrimitives.ReadUInt64LittleEndian(encoded[UIAbi.UICommandFindAll.document_instance..])
        );
        Assert.Equal(".row > label", ReadString(encoded, UIAbi.UICommandFindAll.selector, message));
    }

    [Fact]
    public void AddEventListenerCarriesItsIdentityAndOptions()
    {
        using var builder = new UIMessageBuilder();
        byte[] args = new byte[UIAbi.UICommandListener.Size];
        UIMessageBuilder.U64(args, UIAbi.UICommandListener.command, 1);
        UIMessageBuilder.Element(args, UIAbi.UICommandListener.element, new UIElementId(12, 3));
        UIMessageBuilder.U64(args, UIAbi.UICommandListener.listener, 17);
        UIMessageBuilder.U32(args, UIAbi.UICommandListener.@event, (uint)UIEventId.Key);
        UIMessageBuilder.U32(args, UIAbi.UICommandListener.phase, (uint)UIEventPhase.Start);
        UIMessageBuilder.U32(args, UIAbi.UICommandListener.host, UIAbi.UIListenerHostKind.Managed);
        UIMessageBuilder.U32(args, UIAbi.UICommandListener.options + UIAbi.UIListenerOptions.once, 1);
        ReadOnlySpan<byte> message = builder.Finish(UIAbi.UIPresentationCommand.AddEventListener, args);
        int command = (int)U32(message, 32 + UIAbi.UIPresentationCommands.commands);
        Assert.Equal(UIAbi.UIPresentationCommand.AddEventListener, U32(message, command));
        var encoded = Arguments(message);
        Assert.Equal(17UL, BinaryPrimitives.ReadUInt64LittleEndian(encoded[UIAbi.UICommandListener.listener..]));
        Assert.Equal(1U, U32(encoded, UIAbi.UICommandListener.options + UIAbi.UIListenerOptions.once));
    }

    [Fact]
    public void DirectResultDecodesEngineMintedListenerIdAndRejectsDirtyTail()
    {
        byte[] message = ResultMessage(UIAbi.UICommandResultValue.Listener);
        int payload = 40 + UIAbi.UICommandResult.value + UIAbi.UICommandResultValue.Payload;
        ulong generational = (2UL << 32) | 5UL;
        UIMessageBuilder.U64(message, payload, generational);
        UIWire.Result answer = UIWire.DecodeResult(message);
        Assert.True(answer.Success);
        Assert.Equal(new UIListenerId(generational), answer.Listener);

        message[payload + 8] = 1;
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(message));
    }

    [Fact]
    public void UIListenerIdIsOpaqueWithPublicValueGetterOnly()
    {
        var type = typeof(UIListenerId);
        const System.Reflection.BindingFlags publicInstance =
            System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance;
        Assert.Empty(type.GetConstructors(publicInstance));

        var valueProp = Assert.Single(type.GetProperties(publicInstance));
        Assert.Equal("Value", valueProp.Name);
        Assert.NotNull(valueProp.GetGetMethod());
        Assert.Null(valueProp.GetSetMethod());
        Assert.Equal(42UL, new UIListenerId(42UL).Value);
    }

    [Fact]
    public void DirectResultReadsAnElementListInDocumentOrder()
    {
        byte[] message = ElementsMessage(new UIElementId(9, 2), new UIElementId(5, 1));
        UIWire.Result answer = UIWire.DecodeResult(message);
        Assert.True(answer.Success);
        Assert.Equal(new[] { new UIElementId(9, 2), new UIElementId(5, 1) }, answer.Elements);

        Assert.Empty(UIWire.DecodeResult(ElementsMessage()).Elements);
    }

    [Fact]
    public void DirectResultRejectsAnElementListItCannotTrust()
    {
        byte[] reserved = ElementsMessage(new UIElementId(9, 2));
        UIMessageBuilder.U32(reserved, 40 + UIAbi.UICommandResult.Size + UIAbi.UIElementId.reserved, 1);
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(reserved));

        byte[] outside = ElementsMessage(new UIElementId(9, 2));
        UIMessageBuilder.U32(outside, ElementsReference + UIAbi.UISliceRef.count, 2);
        Assert.Throws<InvalidDataException>(() => UIWire.DecodeResult(outside));
    }

    /// <summary>Where the element list reference sits in an elements answer.</summary>
    private const int ElementsReference = 40 + UIAbi.UICommandResult.value + UIAbi.UICommandResultValue.Payload;

    /// <summary>
    /// A served answer carrying <paramref name="elements"/>, written into the
    /// arena right after the result record.
    /// </summary>
    private static byte[] ElementsMessage(params UIElementId[] elements)
    {
        int list = 40 + UIAbi.UICommandResult.Size;
        byte[] message = ResultMessage(UIAbi.UICommandResultValue.Elements, elements.Length * UIAbi.UIElementId.Size);
        for (int index = 0; index < elements.Length; index++)
            UIMessageBuilder.Element(message, list + index * UIAbi.UIElementId.Size, elements[index]);
        UIMessageBuilder.U32(
            message,
            ElementsReference + UIAbi.UISliceRef.offset,
            elements.Length == 0 ? 0 : (uint)list
        );
        UIMessageBuilder.U32(message, ElementsReference + UIAbi.UISliceRef.count, (uint)elements.Length);
        return message;
    }

    private static byte[] ResultMessage(uint kind, int tail = 0)
    {
        byte[] message = new byte[40 + UIAbi.UICommandResult.Size + tail];
        UIMessageBuilder.U32(message, 0, UIAbi.Schema);
        UIMessageBuilder.U32(message, 4, UIAbi.UIMessageRootKind.DirectResult);
        UIMessageBuilder.U32(message, 8, (uint)message.Length);
        UIMessageBuilder.U32(message, 12, 32);
        UIMessageBuilder.U32(message, 16, (uint)UIAbi.UIDirectResult.Size);
        UIMessageBuilder.U32(message, 20, 40);
        UIMessageBuilder.U32(message, 24, (uint)(UIAbi.UICommandResult.Size + tail));
        UIMessageBuilder.U32(message, 32, 40);
        UIMessageBuilder.U32(message, 36, 1);
        UIMessageBuilder.U64(message, 40 + UIAbi.UICommandResult.command, 1);
        UIMessageBuilder.U32(message, 40 + UIAbi.UICommandResult.value, kind);
        return message;
    }

    private static ReadOnlySpan<byte> Arguments(ReadOnlySpan<byte> message)
    {
        int commands = (int)U32(message, 32 + UIAbi.UIPresentationCommands.commands);
        return message[(commands + UIAbi.UIPresentationCommand.Payload)..];
    }

    private static uint U32(ReadOnlySpan<byte> bytes, int offset) =>
        BinaryPrimitives.ReadUInt32LittleEndian(bytes[offset..]);

    private static float F32(ReadOnlySpan<byte> bytes, int offset) =>
        BinaryPrimitives.ReadSingleLittleEndian(bytes[offset..]);
}
