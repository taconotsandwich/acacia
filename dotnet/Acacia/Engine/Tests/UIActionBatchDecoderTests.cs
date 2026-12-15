using System.Buffers.Binary;
using System.Numerics;
using System.Text;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed decoder reads the engine's own ActionBatch wire message. These
/// build messages byte by byte from the ABI manifest's layout, so the managed
/// side cannot drift from the engine without a test naming the field that moved.
/// </summary>
public class UIActionBatchDecoderTests
{
    private const int HeaderBytes = 32;
    private const int BatchBytes = 56;
    private const int EventBytes = 272;
    private const int ArenaStart = HeaderBytes + BatchBytes;

    [Fact]
    public void ActionBatchesDecodeTheEventsTheyCarry()
    {
        byte[] text = Encoding.UTF8.GetBytes("hello");
        byte[] moved = ActionRecord(4, 9, UIEventId.Hover, UIEventPhase.Update,
            UIActionPayloadKind.Pointer, data =>
        {
            WriteU64(data, 0, 1);
            WriteF32(data, 20, 12.5f);
            WriteF32(data, 24, 20.25f);
            WriteF32(data, 28, 2.5f);
            WriteF32(data, 32, -1.0f);
            WriteF32(data, 36, 1.0f);
            WriteU32(data, 40, 2);
        });
        byte[] changed = ActionRecord(4, 10, UIEventId.Change, UIEventPhase.End,
            UIActionPayloadKind.Value, data =>
        {
            WriteU32(data, 0, (uint)UIValueKind.Text);
            WriteU32(data, 8, (uint)(ArenaStart + (2 * EventBytes)));
            WriteU32(data, 12, (uint)text.Length);
        });
        WriteU32(changed, 64, 1000);
        byte[] message = Message(9, 11, new[] { moved, changed }, text);

        UIActionBatch batch = UIActionBatch.Decode(message);

        Assert.Null(batch.Error);
        Assert.Equal(new UIActionCursor(9), batch.FirstCursor);
        Assert.Equal(new UIActionCursor(11), batch.NextCursor);
        Assert.Equal(2, batch.Events.Length);
        Assert.Equal(new UIElementId(3, 1), batch.Events[0].Source);
        Assert.Equal(new UIElementId(3, 1), batch.Events[0].Origin);
        Assert.Equal(UIEventId.Hover, batch.Events[0].Event);
        Assert.Equal(UIEventPhase.Update, batch.Events[0].Phase);
        Assert.Equal(9ul, batch.Events[0].Sequence);
        UIActionPayload.Pointer pointer = Assert.IsType<UIActionPayload.Pointer>(batch.Events[0].Payload);
        Assert.Equal(new Vector2(12.5f, 20.25f), pointer.Facts.Window);
        Assert.Equal(new Vector2(2.5f, -1.0f), pointer.Facts.Delta);
        Assert.Equal(2u, pointer.Facts.ClickCount);
        Assert.Equal(UIEventId.Change, batch.Events[1].Event);
        Assert.Equal(UIEventPhase.End, batch.Events[1].Phase);
        Assert.Equal(1000u, batch.Events[1].Subject);
        UIActionPayload.Value edited = Assert.IsType<UIActionPayload.Value>(batch.Events[1].Payload);
        Assert.Equal("hello", Assert.IsType<UIValue.Text>(edited.Data).Value);
    }

    [Fact]
    public void ChangedValuesDecodeTheirTypedNumber()
    {
        byte[] changed = ActionRecord(2, 5, UIEventId.Change, UIEventPhase.End,
            UIActionPayloadKind.Value, data =>
        {
            WriteU32(data, 0, (uint)UIValueKind.Number);
            BinaryPrimitives.WriteDoubleLittleEndian(data.AsSpan(8, 8), 0.75);
        });

        UIActionBatch batch = UIActionBatch.Decode(Message(4, 6, new[] { changed }, Array.Empty<byte>()));

        UIActionPayload.Value payload = Assert.IsType<UIActionPayload.Value>(batch.Events[0].Payload);
        UIValue.Number number = Assert.IsType<UIValue.Number>(payload.Data);
        Assert.Equal(0.75, number.Value);
    }

    [Fact]
    public void CollectionActionsRetainTheirAuthoredControlAndRow()
    {
        byte[] context = Encoding.UTF8.GetBytes("field-valueoriginal-row");
        byte[] action = ActionRecord(2, 5, UIEventId.Mount, UIEventPhase.Start,
            UIActionPayloadKind.Mount, data => WriteU32(data, 0, 1));
        WriteU32(action, 200, ArenaStart + EventBytes);
        WriteU32(action, 204, 11);
        WriteU32(action, 208, 1);
        WriteU64(action, 216, 42);
        WriteU32(action, 224, 3);
        WriteU32(action, 232, 1);
        WriteU32(action, 240, 1);
        WriteU32(action, 256, ArenaStart + EventBytes + 11);
        WriteU32(action, 260, 12);
        UIActionEvent decoded = UIActionBatch.Decode(Message(5, 6, new[] { action }, context)).Events[0];
        Assert.Equal("field-value", decoded.AuthoredId);
        Assert.Equal(new UIElementId(42, 3), decoded.CollectionView);
        Assert.Equal(new UICollectionKey(UICollectionKeyKind.Text, 0, "original-row"), decoded.CollectionKey);
        WriteU32(action, 260, 4096);
        Assert.Throws<InvalidDataException>(() => UIActionBatch.Decode(Message(5, 6, new[] { action }, context)));
    }

    [Fact]
    public void StaleCursorsAreAnsweredWithAnOverrunRatherThanSilence()
    {
        byte[] error = new byte[24];
        WriteU32(error, 0, (uint)UIActionReadErrorKind.CursorOverrun);
        WriteU64(error, 8, 12);
        WriteU64(error, 16, 3);

        UIActionBatch batch = UIActionBatch.Decode(
            Message(2, 12, Array.Empty<byte[]>(), Array.Empty<byte>(), error));

        UIActionReadError.CursorOverrun overrun =
            Assert.IsType<UIActionReadError.CursorOverrun>(batch.Error);
        Assert.Equal(new UIActionCursor(12), overrun.OldestAvailable);
        Assert.Equal(3ul, overrun.OldestFrame);
        Assert.Empty(batch.Events);
    }

    [Fact]
    public void PayloadsThatDoNotBelongToTheirActionAreRejected()
    {
        byte[] mounted = ActionRecord(1, 1, UIEventId.Mount, UIEventPhase.Start,
            UIActionPayloadKind.Pointer, data => WriteF32(data, 36, 1.0f));

        Assert.Throws<InvalidDataException>(
            () => UIActionBatch.Decode(Message(0, 2, new[] { mounted }, Array.Empty<byte>())));
    }

    [Fact]
    public void TextThatIsNotUtf8IsRejected()
    {
        byte[] text = new byte[] { 0xff, 0xfe };
        byte[] changed = ActionRecord(1, 1, UIEventId.Change, UIEventPhase.End,
            UIActionPayloadKind.Value, data =>
        {
            WriteU32(data, 0, (uint)UIValueKind.Text);
            WriteU32(data, 8, (uint)(ArenaStart + EventBytes));
            WriteU32(data, 12, (uint)text.Length);
        });

        Assert.Throws<InvalidDataException>(
            () => UIActionBatch.Decode(Message(0, 2, new[] { changed }, text)));
    }

    [Fact]
    public void ReferencesOutsideTheArenaAreRejected()
    {
        byte[] changed = ActionRecord(1, 1, UIEventId.Change, UIEventPhase.End,
            UIActionPayloadKind.Value, data =>
        {
            WriteU32(data, 0, (uint)UIValueKind.Text);
            WriteU32(data, 8, 4096);
            WriteU32(data, 12, 4);
        });

        Assert.Throws<InvalidDataException>(
            () => UIActionBatch.Decode(Message(0, 2, new[] { changed }, Array.Empty<byte>())));
    }

    [Fact]
    public void PanStartsThatReportMovementOfTheirOwnAreRejected()
    {
        byte[] pan = ActionRecord(1, 1, UIEventId.Pan, UIEventPhase.Start,
            UIActionPayloadKind.Pointer, data =>
        {
            WriteF32(data, 28, 1.0f);
            WriteF32(data, 36, 1.0f);
        });

        Assert.Throws<InvalidDataException>(
            () => UIActionBatch.Decode(Message(0, 2, new[] { pan }, Array.Empty<byte>())));
    }

    [Fact]
    public void InactiveUnionFieldsThatAreNotZeroAreRejected()
    {
        byte[] mounted = ActionRecord(1, 1, UIEventId.Mount, UIEventPhase.Start,
            UIActionPayloadKind.Mount, data =>
        {
            WriteU32(data, 0, 2);
            data[119] = 1;
        });

        Assert.Throws<InvalidDataException>(
            () => UIActionBatch.Decode(Message(0, 2, new[] { mounted }, Array.Empty<byte>())));
    }

    [Fact]
    public void MessagesThatAreNotActionBatchesAreRejected()
    {
        byte[] message = Message(0, 0, Array.Empty<byte[]>(), Array.Empty<byte>());
        WriteU32(message, 4, 1);

        Assert.Throws<InvalidDataException>(() => UIActionBatch.Decode(message));
    }

    [Fact]
    public void WheelCarriesItsUnitsAndDispatchPhase()
    {
        byte[] record = ActionRecord(1, 1, UIEventId.Wheel, UIEventPhase.End, UIActionPayloadKind.Wheel, data =>
        {
            WriteF32(data, 48, -2.0f);
            WriteF32(data, 52, 3.0f);
            WriteU32(data, 56, (uint)UIWheelDeltaMode.Line);
        });
        WriteU32(record, 264, (uint)UIDispatchPhase.Bubble);
        UIActionEvent action = UIActionBatch.Decode(Message(1, 2, [record], [])).Events[0];
        var wheel = Assert.IsType<UIActionPayload.Wheel>(action.Payload);
        Assert.Equal(UIDispatchPhase.Bubble, action.DispatchPhase);
        Assert.Equal(new Vector2(-2.0f, 3.0f), wheel.Delta);
        Assert.Equal(UIWheelDeltaMode.Line, wheel.DeltaMode);
        Assert.Null(action.Edited);
    }

    [Theory]
    [InlineData(128, 0x7f800000u)]
    [InlineData(136, 3u)]
    [InlineData(140, 1u)]
    [InlineData(264, 3u)]
    [InlineData(268, 1u)]
    public void InvalidWheelRecordsAreRejected(int offset, uint value)
    {
        byte[] record = ActionRecord(1, 1, UIEventId.Wheel, UIEventPhase.End, UIActionPayloadKind.Wheel, _ => { });
        WriteU32(record, offset, value);
        Assert.Throws<InvalidDataException>(() => UIActionBatch.Decode(Message(1, 2, [record], [])));
    }

    [Fact]
    public void MessagesOfAnotherSchemaVersionAreRejected()
    {
        byte[] message = Message(0, 0, Array.Empty<byte[]>(), Array.Empty<byte>());
        WriteU32(message, 0, uint.MaxValue);

        var error = Assert.Throws<InvalidDataException>(() => UIActionBatch.Decode(message));
        Assert.Equal($"UI message header: unsupported version {uint.MaxValue}; expected {UIAbi.Schema}.", error.Message);
    }

    /// <summary>One action record addressed to element 3, generation 1.</summary>
    private static byte[] ActionRecord(
        ulong frame,
        ulong sequence,
        UIEventId @event,
        UIEventPhase phase,
        UIActionPayloadKind payloadKind,
        Action<byte[]> writePayload)
    {
        byte[] record = new byte[EventBytes];
        WriteU64(record, 0, frame);
        WriteU64(record, 8, sequence);
        WriteU64(record, 16, 7);
        WriteU64(record, 24, 3);
        WriteU32(record, 32, 1);
        WriteU64(record, 40, 3);
        WriteU32(record, 48, 1);
        WriteU32(record, 56, (uint)@event);
        WriteU32(record, 60, (uint)phase);
        WriteU32(record, 72, (uint)payloadKind);
        WriteU32(record, 264, (uint)UIDispatchPhase.Target);
        byte[] payload = new byte[120];
        writePayload(payload);
        payload.CopyTo(record, 80);
        return record;
    }

    /// <summary>
    /// One ActionBatch message: the header, the batch record, then an arena
    /// holding the action list followed by whatever the actions point at.
    /// </summary>
    private static byte[] Message(
        ulong firstCursor,
        ulong nextCursor,
        IReadOnlyList<byte[]> events,
        byte[] arenaTail,
        byte[]? error = null)
    {
        int listBytes = events.Count * EventBytes;
        int arenaBytes = listBytes + arenaTail.Length;
        byte[] message = new byte[ArenaStart + arenaBytes];
        WriteU32(message, 0, UIAbi.Schema);
        WriteU32(message, 4, 2);
        WriteU32(message, 8, (uint)message.Length);
        WriteU32(message, 12, HeaderBytes);
        WriteU32(message, 16, BatchBytes);
        WriteU32(message, 20, arenaBytes == 0 ? 0u : ArenaStart);
        WriteU32(message, 24, (uint)arenaBytes);
        WriteU64(message, 32, firstCursor);
        WriteU64(message, 40, nextCursor);
        if (error is not null)
        {
            WriteU32(message, 48, 1);
            error.CopyTo(message, 56);
        }
        WriteU32(message, 80, events.Count == 0 ? 0u : ArenaStart);
        WriteU32(message, 84, (uint)events.Count);
        for (int index = 0; index < events.Count; index++)
            events[index].CopyTo(message, ArenaStart + (index * EventBytes));
        arenaTail.CopyTo(message, ArenaStart + listBytes);
        return message;
    }

    private static void WriteU32(byte[] target, int offset, uint value) =>
        BinaryPrimitives.WriteUInt32LittleEndian(target.AsSpan(offset, 4), value);

    private static void WriteU64(byte[] target, int offset, ulong value) =>
        BinaryPrimitives.WriteUInt64LittleEndian(target.AsSpan(offset, 8), value);

    private static void WriteF32(byte[] target, int offset, float value) =>
        BinaryPrimitives.WriteSingleLittleEndian(target.AsSpan(offset, 4), value);
}
