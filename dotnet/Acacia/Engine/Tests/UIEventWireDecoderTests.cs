using System.Buffers.Binary;
using System.Numerics;
using System.Text;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed decoder reads the engine's canonical <c>UIEventRecord</c> + local arena payload.
/// These tests build payloads byte by byte from the ABI manifest's layout so managed decoding
/// cannot drift from the engine without naming the field that moved.
/// </summary>
public class UIEventWireDecoderTests
{
    private const int EventBytes = UIAbi.UIEventRecord.Size;

    [Fact]
    public void PointerEventDecodesPointerFactsAndCoordinates()
    {
        byte[] record = EventRecord(UIEventId.Hover, UIEventPhase.Update, UIActionPayloadKind.Pointer, data =>
        {
            WriteU64(data, 0, 1);
            WriteF32(data, 20, 12.5f);
            WriteF32(data, 24, 20.25f);
            WriteF32(data, 28, 2.5f);
            WriteF32(data, 32, -1.0f);
            WriteF32(data, 36, 1.0f);
            WriteU32(data, 40, 2);
        });

        UIEvent decoded = UIWire.ReadEngineUIEvent(record, frame: 4, sequence: 9);

        var pointer = Assert.IsType<PointerEvent>(decoded);
        Assert.Equal("pointermove", pointer.EventType);
        Assert.Equal(new UIElementId(3, 1), pointer.CurrentTarget);
        Assert.Equal(new UIElementId(3, 1), pointer.Target);
        Assert.Equal(4ul, pointer.Frame);
        Assert.Equal(9ul, pointer.Sequence);
        Assert.True(pointer.Bubbles);
        Assert.True(pointer.Composed);
        Assert.False(pointer.Cancelable);
        Assert.Equal(1ul, pointer.PointerId);
        Assert.Equal(12.5f, pointer.ClientX);
        Assert.Equal(20.25f, pointer.ClientY);
        Assert.Equal(2.5f, pointer.MovementX);
        Assert.Equal(-1.0f, pointer.MovementY);
        Assert.Equal(1.0f, pointer.Pressure);
        Assert.Equal(2u, pointer.ClickCount);
    }

    [Fact]
    public void InputAndChangeEventsDecodeTypedValues()
    {
        byte[] text = Encoding.UTF8.GetBytes("hello");
        byte[] record = EventRecord(UIEventId.Change, UIEventPhase.End, UIActionPayloadKind.Value, data =>
        {
            WriteU32(data, 0, (uint)UIValueKind.Text);
            WriteU32(data, 8, 0);
            WriteU32(data, 12, (uint)text.Length);
        });
        WriteU32(record, UIAbi.UIEventRecord.subject, (uint)UIPropertyId.Value);

        var input = Assert.IsType<InputEvent>(UIWire.ReadEngineUIEvent(Concat(record, text), 4, 10));
        Assert.Equal("change", input.EventType);
        Assert.Equal(UIPropertyId.Value, input.Property);
        Assert.Equal("hello", Assert.IsType<UIValue.Text>(input.Value).Value);

        byte[] numRecord = EventRecord(UIEventId.Input, UIEventPhase.End, UIActionPayloadKind.Value, data =>
        {
            WriteU32(data, 0, (uint)UIValueKind.Number);
            BinaryPrimitives.WriteDoubleLittleEndian(data.AsSpan(8, 8), 0.75);
        });
        var numInput = Assert.IsType<InputEvent>(UIWire.ReadEngineUIEvent(numRecord, 2, 5));
        Assert.Equal("input", numInput.EventType);
        Assert.Equal(0.75, Assert.IsType<UIValue.Number>(numInput.Value).Value);
    }

    [Fact]
    public void KeyboardEventDecodesKeyAndModifierFlags()
    {
        byte[] key = Encoding.UTF8.GetBytes("Enter");
        byte[] record = EventRecord(UIEventId.Key, UIEventPhase.Start, UIActionPayloadKind.Value, data =>
        {
            WriteU32(data, 0, (uint)UIValueKind.Text);
            WriteU32(data, 8, 0);
            WriteU32(data, 12, (uint)key.Length);
        });
        WriteU32(record, UIAbi.UIEventRecord.modifiers, (uint)(UIActionModifiers.Shift | UIActionModifiers.Control));

        var keyboard = Assert.IsType<KeyboardEvent>(UIWire.ReadEngineUIEvent(Concat(record, key), 1, 2));
        Assert.Equal("keydown", keyboard.EventType);
        Assert.Equal("Enter", keyboard.Key);
        Assert.True(keyboard.ShiftKey);
        Assert.True(keyboard.CtrlKey);
        Assert.False(keyboard.AltKey);
        Assert.False(keyboard.MetaKey);
        Assert.True(keyboard.Cancelable);
    }

    [Fact]
    public void FocusToggleCommandDragAndScrollDecodeTheirTypedPayloads()
    {
        byte[] focusRecord = EventRecord(UIEventId.Focus, UIEventPhase.Start, UIActionPayloadKind.Focus, data =>
        {
            WriteU32(data, 0, 1);
            WriteU64(data, 8, 9);
            WriteU32(data, 16, 2);
        });
        var focus = Assert.IsType<FocusEvent>(UIWire.ReadEngineUIEvent(focusRecord, 1, 1));
        Assert.Equal("focus", focus.EventType);
        Assert.Equal(new UIElementId(9, 2), focus.RelatedTarget);

        byte[] toggleRecord = EventRecord(UIEventId.Popup, UIEventPhase.Start, UIActionPayloadKind.Popup, data =>
        {
            WriteU64(data, UIAbi.UIActionPopup.popup, 14);
            WriteU32(data, UIAbi.UIActionPopup.popup + 8, 3);
            WriteU32(data, UIAbi.UIActionPopup.reason, (uint)UIPopupReason.Invoke);
        });
        var toggle = Assert.IsType<ToggleEvent>(UIWire.ReadEngineUIEvent(toggleRecord, 1, 2));
        Assert.Equal("toggle", toggle.EventType);
        Assert.Equal(new UIElementId(14, 3), toggle.Popup);
        Assert.True(toggle.IsOpen);
        Assert.Equal(UIPopupReason.Invoke, toggle.Reason);

        byte[] commandRecord = EventRecord(UIEventId.Command, UIEventPhase.End, UIActionPayloadKind.Command, data =>
        {
            WriteU32(data, 0, 42);
        });
        var command = Assert.IsType<CommandEvent>(UIWire.ReadEngineUIEvent(commandRecord, 1, 3));
        Assert.Equal("command", command.EventType);
        Assert.Equal(new UIActionId(42), command.Command);
        Assert.Null(command.Argument);

        byte[] dragRecord = EventRecord(UIEventId.Drag, UIEventPhase.Start, UIActionPayloadKind.Drag, data =>
        {
            WriteU64(data, UIAbi.UIActionDrag.source, 5);
            WriteU32(data, UIAbi.UIActionDrag.source + 8, 1);
            WriteF32(data, UIAbi.UIActionDrag.facts + 20, 33.0f);
            WriteF32(data, UIAbi.UIActionDrag.facts + 24, 44.0f);
            WriteU32(data, UIAbi.UIActionDrag.value, (uint)UIValueKind.Integer);
            WriteU64(data, UIAbi.UIActionDrag.value + 8, 77);
        });
        var drag = Assert.IsType<DragEvent>(UIWire.ReadEngineUIEvent(dragRecord, 1, 4));
        Assert.Equal("dragstart", drag.EventType);
        Assert.Equal(new UIElementId(5, 1), drag.Source);
        Assert.Null(drag.DropTarget);
        Assert.Equal(33.0f, drag.ClientX);
        Assert.Equal(44.0f, drag.ClientY);
        Assert.Equal(77L, Assert.IsType<UIValue.Integer>(drag.Value).Value);

        byte[] scrollRecord = EventRecord(UIEventId.Scroll, UIEventPhase.Update, UIActionPayloadKind.Scroll, data =>
        {
            WriteF32(data, 0, 4.0f);
            WriteF32(data, 4, -8.5f);
        });
        UIEvent scroll = UIWire.ReadEngineUIEvent(scrollRecord, 1, 5);
        Assert.Equal("scroll", scroll.EventType);
        Assert.Equal(new Vector2(4.0f, -8.5f), scroll.ScrollDelta);
    }

    [Fact]
    public void CollectionEventsRetainTheirAuthoredControlAndRow()
    {
        byte[] context = Encoding.UTF8.GetBytes("field-valueoriginal-row");
        byte[] record = EventRecord(UIEventId.Click, UIEventPhase.End, UIActionPayloadKind.Pointer, _ => { });
        WriteU32(record, UIAbi.UIEventRecord.authored_id, 0);
        WriteU32(record, UIAbi.UIEventRecord.authored_id + 4, 11);
        WriteU32(record, UIAbi.UIEventRecord.collection_view, 1);
        WriteU64(record, UIAbi.UIEventRecord.collection_view + 8, 42);
        WriteU32(record, UIAbi.UIEventRecord.collection_view + 16, 3);
        WriteU32(record, UIAbi.UIEventRecord.collection_key, 1);
        WriteU32(record, UIAbi.UIEventRecord.collection_key + 8, (uint)UICollectionKeyKind.Text);
        WriteU32(record, UIAbi.UIEventRecord.collection_key + 24, 11);
        WriteU32(record, UIAbi.UIEventRecord.collection_key + 28, 12);

        UIEvent decoded = UIWire.ReadEngineUIEvent(Concat(record, context), 2, 5);
        Assert.Equal("field-value", decoded.AuthoredId);
        Assert.Equal(new UIElementId(42, 3), decoded.CollectionView);
        Assert.Equal(new UICollectionKey(UICollectionKeyKind.Text, 0, "original-row"), decoded.CollectionKey);

        WriteU32(record, UIAbi.UIEventRecord.collection_key + 28, 4096);
        Assert.Throws<InvalidDataException>(() => UIWire.ReadEngineUIEvent(Concat(record, context), 2, 5));
    }

    [Fact]
    public void PayloadsThatDoNotBelongToTheirEventAreRejected()
    {
        byte[] bad = EventRecord(UIEventId.Click, UIEventPhase.End, UIActionPayloadKind.None, _ => { });
        Assert.Throws<InvalidDataException>(() => UIWire.ReadEngineUIEvent(bad, 1, 1));
    }

    [Fact]
    public void TextThatIsNotUtf8IsRejected()
    {
        byte[] text = new byte[] { 0xff, 0xfe };
        byte[] changed = EventRecord(UIEventId.Change, UIEventPhase.End, UIActionPayloadKind.Value, data =>
        {
            WriteU32(data, 0, (uint)UIValueKind.Text);
            WriteU32(data, 8, 0);
            WriteU32(data, 12, (uint)text.Length);
        });

        Assert.Throws<InvalidDataException>(() => UIWire.ReadEngineUIEvent(Concat(changed, text), 1, 1));
    }

    [Fact]
    public void ReferencesOutsideTheArenaAreRejected()
    {
        byte[] changed = EventRecord(UIEventId.Change, UIEventPhase.End, UIActionPayloadKind.Value, data =>
        {
            WriteU32(data, 0, (uint)UIValueKind.Text);
            WriteU32(data, 8, 4096);
            WriteU32(data, 12, 4);
        });

        Assert.Throws<InvalidDataException>(() => UIWire.ReadEngineUIEvent(changed, 1, 1));
    }

    [Theory]
    [InlineData(0u)]
    [InlineData(5u)]
    [InlineData(6u)]
    [InlineData(17u)]
    public void RemovedEventIdsAreRejected(uint removedId)
    {
        byte[] removed = EventRecord((UIEventId)removedId, UIEventPhase.Start, UIActionPayloadKind.None, _ => { });
        Assert.Throws<InvalidDataException>(() => UIWire.ReadEngineUIEvent(removed, 1, 1));
    }

    [Fact]
    public void InactiveUnionFieldsThatAreNotZeroAreRejected()
    {
        byte[] reset = EventRecord(UIEventId.Reset, UIEventPhase.End, UIActionPayloadKind.None, data =>
        {
            data[119] = 1;
        });

        Assert.Throws<InvalidDataException>(() => UIWire.ReadEngineUIEvent(reset, 1, 1));
    }

    [Fact]
    public void WheelCarriesItsUnitsAndDispatchPhase()
    {
        byte[] record = EventRecord(UIEventId.Wheel, UIEventPhase.End, UIActionPayloadKind.Wheel, data =>
        {
            WriteF32(data, UIAbi.UIActionWheel.facts + 20, 10.0f);
            WriteF32(data, UIAbi.UIActionWheel.facts + 24, 15.0f);
            WriteF32(data, UIAbi.UIActionWheel.delta_x, -2.0f);
            WriteF32(data, UIAbi.UIActionWheel.delta_y, 3.0f);
            WriteU32(data, UIAbi.UIActionWheel.delta_mode, (uint)UIWheelDeltaMode.Line);
        });
        WriteU32(record, UIAbi.UIEventRecord.dispatch_phase, (uint)UIDispatchPhase.Bubble);

        var wheel = Assert.IsType<WheelEvent>(UIWire.ReadEngineUIEvent(record, 1, 1));
        Assert.Equal("wheel", wheel.EventType);
        Assert.Equal(UIDispatchPhase.Bubble, wheel.DispatchPhase);
        Assert.Equal(-2.0f, wheel.DeltaX);
        Assert.Equal(3.0f, wheel.DeltaY);
        Assert.Equal(UIWheelDeltaMode.Line, wheel.DeltaMode);
        Assert.Equal(10.0f, wheel.ClientX);
        Assert.Equal(15.0f, wheel.ClientY);
    }

    [Theory]
    [InlineData(128, 0x7f800000u)]
    [InlineData(136, 3u)]
    [InlineData(140, 1u)]
    [InlineData(264, 3u)]
    [InlineData(268, 1u)]
    public void InvalidWheelRecordsAreRejected(int offset, uint value)
    {
        byte[] record = EventRecord(UIEventId.Wheel, UIEventPhase.End, UIActionPayloadKind.Wheel, _ => { });
        WriteU32(record, offset, value);
        Assert.Throws<InvalidDataException>(() => UIWire.ReadEngineUIEvent(record, 1, 1));
    }

    [Fact]
    public void TruncatedPayloadsAreRejected()
    {
        Assert.Throws<InvalidDataException>(() => UIWire.ReadEngineUIEvent(new byte[EventBytes - 1], 1, 1));
    }

    private static byte[] EventRecord(
        UIEventId @event,
        UIEventPhase phase,
        UIActionPayloadKind payloadKind,
        Action<byte[]> writePayload
    )
    {
        byte[] record = new byte[EventBytes];
        WriteU64(record, UIAbi.UIEventRecord.window, 7);
        WriteU64(record, UIAbi.UIEventRecord.source, 3);
        WriteU32(record, UIAbi.UIEventRecord.source + 8, 1);
        WriteU64(record, UIAbi.UIEventRecord.origin, 3);
        WriteU32(record, UIAbi.UIEventRecord.origin + 8, 1);
        WriteU32(record, UIAbi.UIEventRecord.@event, (uint)@event);
        WriteU32(record, UIAbi.UIEventRecord.phase, (uint)phase);
        WriteU32(record, UIAbi.UIEventRecord.payload, (uint)payloadKind);
        WriteU32(record, UIAbi.UIEventRecord.dispatch_phase, (uint)UIDispatchPhase.Target);
        byte[] payload = new byte[120];
        writePayload(payload);
        payload.CopyTo(record, UIAbi.UIEventRecord.payload + UIAbi.UIActionPayload.Payload);
        return record;
    }

    private static byte[] Concat(byte[] record, byte[] arena)
    {
        byte[] combined = new byte[record.Length + arena.Length];
        record.CopyTo(combined, 0);
        arena.CopyTo(combined, record.Length);
        return combined;
    }

    private static void WriteU32(byte[] target, int offset, uint value) =>
        BinaryPrimitives.WriteUInt32LittleEndian(target.AsSpan(offset, 4), value);

    private static void WriteU64(byte[] target, int offset, ulong value) =>
        BinaryPrimitives.WriteUInt64LittleEndian(target.AsSpan(offset, 8), value);

    private static void WriteF32(byte[] target, int offset, float value) =>
        BinaryPrimitives.WriteSingleLittleEndian(target.AsSpan(offset, 4), value);
}
