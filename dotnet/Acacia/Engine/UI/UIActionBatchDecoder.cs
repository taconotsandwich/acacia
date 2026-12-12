using System.Buffers.Binary;
using System.Collections.Immutable;
using System.Numerics;
using System.Text;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.UI;

/// <summary>
/// Decoding of the ActionBatch wire message the engine writes. The layout is
/// the engine's own ABI manifest: one 32-byte header, one root record, and one
/// byte arena that variable-length payloads point into with message-relative
/// offsets. Every reference is resolved against the declared arena and every
/// field against its declared constraint before a record is exposed, so a
/// malformed message raises instead of reaching a caller.
/// </summary>
internal static partial class UiWire
{
    private const uint SchemaVersion = UiAbi.Schema;
    private const uint RootKindActionBatch = 2;
    private const uint MaxMessageBytes = 64 * 1024 * 1024;
    private const uint MaxListCount = 1024 * 1024;
    private const int MessageAlign = 8;
    private const int HeaderBytes = 32;
    private const int BatchBytes = 56;
    private const int EventBytes = UiAbi.UiActionEvent.Size;
    private const int ElementIdBytes = 16;
    private const int PointerFactsBytes = UiAbi.UiPointerFacts.Size;
    private const int ValueBytes = 32;
    private const int CollectionKeyBytes = 24;
    private const int PayloadDataOffset = UiAbi.UiActionPayload.Payload;
    private const int PayloadDataBytes = UiAbi.UiActionPayload.Size - PayloadDataOffset;
    private const int ValueDataOffset = 8;
    private const int ValueDataBytes = 24;

    /// <summary>
    /// Decode one ActionBatch message.
    /// </summary>
    /// <exception cref="InvalidDataException">The message is not a well-formed action batch.</exception>
    internal static UiActionEvent ReadEngineUiEvent(ReadOnlySpan<byte> payload, ulong frame, ulong sequence)
    {
        if (payload.Length < EventBytes)
            throw Malformed($"UI action payload {payload.Length} is shorter than {EventBytes} bytes");
        ReadOnlySpan<byte> record = payload[..EventBytes];
        ReadOnlySpan<byte> localArena = payload[EventBytes..];
        var envelope = new Envelope(0, 0, (uint)localArena.Length);
        return ReadEvent(localArena, envelope, record) with
        {
            Frame = frame,
            Sequence = sequence,
        };
    }

    internal static UiActionBatch DecodeActions(ReadOnlySpan<byte> message)
    {
        Envelope envelope = Envelope.Read(message, RootKindActionBatch, BatchBytes);
        ReadOnlySpan<byte> root = message.Slice((int)envelope.RootOffset, BatchBytes);
        UiActionReadError? error = ReadReadError(root.Slice(16, 32));
        ImmutableArray<UiActionEvent> events = ReadEvents(message, envelope, root.Slice(48, 8));
        if (error is not null && events.Length != 0)
            throw Malformed("an action batch that reports an error carries no events");
        return new UiActionBatch(
            new UiActionCursor(ReadU64(root, 0)),
            new UiActionCursor(ReadU64(root, 8)),
            error,
            events);
    }

    internal readonly record struct Envelope(uint RootOffset, uint ArenaOffset, uint ArenaLength)
    {
        internal static Envelope Read(ReadOnlySpan<byte> message, uint expectedKind, int expectedSize)
        {
            if (message.Length < HeaderBytes)
                throw Malformed("message is shorter than its header");
            if (message.Length > MaxMessageBytes)
                throw Malformed("message is longer than the ABI allows");
            uint schema = ReadU32(message, 0);
            if (schema != SchemaVersion)
                throw new InvalidDataException(
                    $"UI message header: unsupported version {schema}; expected {SchemaVersion}.");
            uint rootKind = ReadU32(message, 4);
            if (rootKind != expectedKind)
                throw Malformed($"message root kind {rootKind} is not an action batch");
            if (ReadU32(message, 8) != (uint)message.Length)
                throw Malformed("total_byte_len does not match the supplied byte length");
            uint rootOffset = ReadU32(message, 12);
            if (ReadU32(message, 16) != expectedSize)
                throw Malformed("root_byte_len is not the size of an action batch");
            uint arenaOffset = ReadU32(message, 20);
            uint arenaLength = ReadU32(message, 24);
            if (ReadU32(message, 28) != 0)
                throw Malformed("message header reserved field is not zero");
            if (arenaLength == 0 && arenaOffset != 0)
                throw Malformed("an empty arena must have a zero offset");

            uint rootEnd = CheckRange("root", rootOffset, (uint)expectedSize, (uint)message.Length);
            if (arenaLength != 0)
            {
                uint arenaEnd = CheckRange("arena", arenaOffset, arenaLength, (uint)message.Length);
                if (rootOffset < arenaEnd && arenaOffset < rootEnd)
                    throw Malformed("root and arena ranges overlap");
            }
            return new Envelope(rootOffset, arenaOffset, arenaLength);
        }

        private static uint CheckRange(string what, uint offset, uint length, uint total)
        {
            if (offset < HeaderBytes)
                throw Malformed($"{what} starts inside the message header");
            if (offset % MessageAlign != 0)
                throw Malformed($"{what} offset {offset} is not {MessageAlign}-byte aligned");
            ulong end = (ulong)offset + length;
            if (end > total)
                throw Malformed($"{what} runs past the end of the message");
            return (uint)end;
        }
    }

    /// <summary>Resolve one arena reference, canonically empty at offset zero.</summary>
    private static ReadOnlySpan<byte> ArenaSlice(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        string what,
        uint offset,
        uint length,
        int align)
    {
        if (length == 0)
        {
            if (offset != 0)
                throw Malformed($"an empty {what} reference must have a zero offset");
            return ReadOnlySpan<byte>.Empty;
        }
        if (offset % align != 0)
            throw Malformed($"{what} offset {offset} is not {align}-byte aligned");
        ulong end = (ulong)offset + length;
        if (offset < envelope.ArenaOffset || end > (ulong)envelope.ArenaOffset + envelope.ArenaLength)
            throw Malformed($"{what} lies outside the message arena");
        return message.Slice((int)offset, (int)length);
    }

    private static ImmutableArray<UiActionEvent> ReadEvents(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> reference)
    {
        uint offset = ReadU32(reference, 0);
        uint count = ReadU32(reference, 4);
        if (count > MaxListCount)
            throw Malformed($"an action list of {count} is longer than the ABI allows");
        ReadOnlySpan<byte> bytes = ArenaSlice(
            message,
            envelope,
            "action list",
            offset,
            count * (uint)EventBytes,
            MessageAlign);
        ImmutableArray<UiActionEvent>.Builder events = ImmutableArray.CreateBuilder<UiActionEvent>((int)count);
        for (int index = 0; index < count; index++)
            events.Add(ReadEvent(message, envelope, bytes.Slice(index * EventBytes, EventBytes)));
        return events.MoveToImmutable();
    }

    private static UiActionEvent ReadEvent(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> record)
    {
        UiEventId @event = (UiEventId)ReadEnum(
            record, UiAbi.UiActionEvent.@event, (uint)UiEventId.FocusOut, "action event");
        UiEventPhase phase = (UiEventPhase)ReadEnum(
            record, UiAbi.UiActionEvent.phase, (uint)UiEventPhase.Cancel, "action phase");
        var dispatchPhase = (UiDispatchPhase)ReadEnum(
            record, UiAbi.UiActionEvent.dispatch_phase, (uint)UiDispatchPhase.Bubble, "dispatch phase");
        RequireZero(record.Slice(UiAbi.UiActionEvent.reserved, 4), "action record");
        UiActionModifiers modifiers = (UiActionModifiers)ReadMask(
            record, UiAbi.UiActionEvent.modifiers, 0b1111u, "action modifiers");
        UiActionPayload payload = ReadPayload(
            message,
            envelope,
            record.Slice(UiAbi.UiActionEvent.payload, UiAbi.UiActionPayload.Size),
            @event,
            phase);
        if (@event == UiEventId.Pan
            && phase != UiEventPhase.Update
            && payload is UiActionPayload.Pointer pan
            && pan.Facts.Delta != Vector2.Zero)
            throw Malformed($"a pan {phase} action reports movement of its own");
        UiElementId? view = ReadOptionalElementId(record.Slice(UiAbi.UiActionEvent.collection_view, UiAbi.UiOptionElementId.Size));
        ReadOnlySpan<byte> keyOption = record.Slice(UiAbi.UiActionEvent.collection_key, UiAbi.UiOptionCollectionKey.Size);
        UiCollectionKey? key = null;
        if (ReadPresence(keyOption, "collection key"))
            key = ReadCollectionKey(message, envelope, keyOption.Slice(8, CollectionKeyBytes));
        else
            RequireZero(keyOption.Slice(8, CollectionKeyBytes), "absent collection key");
        if ((view is null) != (key is null))
            throw Malformed("an action's collection view and key must both be present or absent");
        return new UiActionEvent(
            ReadU64(record, 0),
            ReadU64(record, 8),
            ReadU64(record, 16),
            ReadElementId(record.Slice(UiAbi.UiActionEvent.source, ElementIdBytes)),
            @event,
            phase,
            modifiers,
            payload,
            ReadText(message, envelope, record.Slice(UiAbi.UiActionEvent.authored_id, UiAbi.UiStringRef.Size)),
            view,
            key)
        {
            Origin = ReadElementId(record.Slice(UiAbi.UiActionEvent.origin, ElementIdBytes)),
            Subject = ReadU32(record, UiAbi.UiActionEvent.subject),
            DispatchPhase = dispatchPhase,
        };
    }

    /// <summary>How many payload bytes one variant occupies; the rest is zero.</summary>
    private static int PayloadBytesOf(UiActionPayloadKind kind) => kind switch
    {
        UiActionPayloadKind.None => 0,
        UiActionPayloadKind.Mount => UiAbi.UiActionMount.Size,
        UiActionPayloadKind.Pointer => PointerFactsBytes,
        UiActionPayloadKind.Scroll => UiAbi.UiActionScroll.Size,
        UiActionPayloadKind.Pinch => UiAbi.UiActionPinch.Size,
        UiActionPayloadKind.Focus => UiAbi.UiOptionElementId.Size,
        UiActionPayloadKind.Value => ValueBytes,
        UiActionPayloadKind.Command => UiAbi.UiActionCommand.Size,
        UiActionPayloadKind.Drag => UiAbi.UiActionDrag.Size,
        UiActionPayloadKind.Popup => UiAbi.UiActionPopup.Size,
        UiActionPayloadKind.Wheel => UiAbi.UiActionWheel.Size,
        _ => throw Malformed($"unknown action payload kind {(uint)kind}"),
    };

    private static UiActionPayload ReadPayload(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> union,
        UiEventId @event,
        UiEventPhase phase)
    {
        var payloadKind = (UiActionPayloadKind)ReadEnum(
            union,
            0,
            (uint)UiActionPayloadKind.Wheel,
            "action payload kind");
        if (!UiAbi.TryEventPayload((uint)@event, (uint)phase, out uint expected))
            throw Malformed($"no {@event} {phase} action is published");
        if ((uint)payloadKind != expected)
            throw Malformed($"a {@event} {phase} action cannot carry a {payloadKind} payload");
        ReadOnlySpan<byte> data = union.Slice(PayloadDataOffset, PayloadDataBytes);
        RequireZero(data[PayloadBytesOf(payloadKind)..], "action payload");
        return payloadKind switch
        {
            UiActionPayloadKind.None => new UiActionPayload.None(),
            UiActionPayloadKind.Mount => new UiActionPayload.Mount(ReadU32(data, 0)),
            UiActionPayloadKind.Pointer => new UiActionPayload.Pointer(ReadPointerFacts(data)),
            UiActionPayloadKind.Scroll => new UiActionPayload.Scroll(
                new Vector2(ReadF32(data, 0, "scroll delta"), ReadF32(data, 4, "scroll delta"))),
            UiActionPayloadKind.Pinch => ReadPinch(data),
            UiActionPayloadKind.Focus => new UiActionPayload.Focus(
                ReadOptionalElementId(data.Slice(0, 24))),
            UiActionPayloadKind.Value => new UiActionPayload.Value(
                ReadValue(message, envelope, data.Slice(0, ValueBytes))),
            UiActionPayloadKind.Command => ReadCommand(
                message, envelope, data.Slice(0, UiAbi.UiActionCommand.Size)),
            UiActionPayloadKind.Drag => ReadDrag(
                message, envelope, data.Slice(0, UiAbi.UiActionDrag.Size)),
            UiActionPayloadKind.Wheel => ReadWheel(data),
            UiActionPayloadKind.Popup => new UiActionPayload.Popup(
                ReadElementId(data.Slice(UiAbi.UiActionPopup.popup, ElementIdBytes)),
                (UiPopupReason)ReadEnum(
                    data, UiAbi.UiActionPopup.reason, (uint)UiPopupReason.Replaced, "popup reason")),
            _ => throw Malformed($"unknown action payload kind {(uint)payloadKind}"),
        };
    }

    private static UiActionPayload ReadWheel(ReadOnlySpan<byte> data)
    {
        RequireZero(data.Slice(UiAbi.UiActionWheel.reserved, 4), "wheel payload");
        return new UiActionPayload.Wheel(
            ReadPointerFacts(data.Slice(UiAbi.UiActionWheel.facts, PointerFactsBytes)),
            new Vector2(
                ReadF32(data, UiAbi.UiActionWheel.delta_x, "wheel delta"),
                ReadF32(data, UiAbi.UiActionWheel.delta_y, "wheel delta")),
            (UiWheelDeltaMode)ReadEnum(
                data, UiAbi.UiActionWheel.delta_mode, (uint)UiWheelDeltaMode.Page, "wheel delta mode"));
    }

    private static UiActionPayload ReadPinch(ReadOnlySpan<byte> data)
    {
        float scale = ReadF32(data, 8, "pinch scale");
        if (scale <= 0.0f)
            throw Malformed("pinch scale is not positive");
        return new UiActionPayload.Pinch(
            new Vector2(ReadF32(data, 0, "pinch center"), ReadF32(data, 4, "pinch center")),
            scale,
            ReadF32(data, 12, "pinch rotation"));
    }

    private static UiActionPayload ReadCommand(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> record)
    {
        UiValue? argument = null;
        ReadOnlySpan<byte> option = record.Slice(8, 40);
        if (ReadPresence(option, "command argument"))
            argument = ReadValue(message, envelope, option.Slice(8, ValueBytes));
        else
            RequireZero(option.Slice(8, ValueBytes), "absent command argument");
        return new UiActionPayload.Command(new UiActionId(ReadU32(record, 0)), argument);
    }

    private static UiActionPayload ReadDrag(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> record)
    {
        return new UiActionPayload.Drag(
            ReadElementId(record.Slice(UiAbi.UiActionDrag.source, ElementIdBytes)),
            ReadOptionalElementId(
                record.Slice(UiAbi.UiActionDrag.target, UiAbi.UiOptionElementId.Size)),
            ReadPointerFacts(record.Slice(UiAbi.UiActionDrag.facts, PointerFactsBytes)),
            ReadValue(message, envelope, record.Slice(UiAbi.UiActionDrag.value, ValueBytes)));
    }

    private static UiPointerFacts ReadPointerFacts(ReadOnlySpan<byte> record)
    {
        float pressure = ReadF32(record, UiAbi.UiPointerFacts.pressure, "pointer pressure");
        if (pressure < 0.0f || pressure > 1.0f)
            throw Malformed("pointer pressure is outside [0, 1]");
        return new UiPointerFacts(
            ReadU64(record, 0),
            (UiPointerType)ReadEnum(record, 8, (uint)UiPointerType.Ray, "pointer type"),
            (UiPointerButton)ReadEnum(record, 12, (uint)UiPointerButton.Forward, "pointer button"),
            (UiPointerButtons)ReadMask(record, 16, UiAbi.UiPointerButtons.AllBits, "pointer buttons"),
            new Vector2(ReadF32(record, 20, "pointer position"), ReadF32(record, 24, "pointer position")),
            new Vector2(ReadF32(record, 28, "pointer delta"), ReadF32(record, 32, "pointer delta")),
            pressure,
            ReadU32(record, UiAbi.UiPointerFacts.click_count));
    }

    private static UiValue ReadValue(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> union)
    {
        var kind = (UiValueKind)ReadEnum(union, 0, (uint)UiValueKind.Vec4, "value kind");
        ReadOnlySpan<byte> data = union.Slice(ValueDataOffset, ValueDataBytes);
        RequireZero(data[ValueBytesOf(kind)..], "value payload");
        return kind switch
        {
            UiValueKind.None => UiValue.None.Instance,
            UiValueKind.Boolean => new UiValue.Boolean(ReadBool(data, 0, "boolean value")),
            UiValueKind.Integer => new UiValue.Integer((long)ReadU64(data, 0)),
            UiValueKind.Number => new UiValue.Number(ReadF64(data, 0, "number value")),
            UiValueKind.Text => new UiValue.Text(ReadText(message, envelope, data.Slice(0, 8))),
            UiValueKind.Color => new UiValue.Color(ReadColor(data)),
            // Asset identifiers cross the boundary as RFC 4122 big-endian bytes,
            // the same convention UICanvas uses for a document id.
            UiValueKind.AssetId => new UiValue.AssetId(UuidConvert.FromBigEndian(data.Slice(0, 16))),
            UiValueKind.CollectionKey => new UiValue.CollectionKey(
                ReadCollectionKey(message, envelope, data.Slice(0, CollectionKeyBytes))),
            UiValueKind.CollectionKeys => new UiValue.CollectionKeys(
                ReadCollectionKeys(message, envelope, data.Slice(0, 8))),
            UiValueKind.Vec2 => new UiValue.Vec2(new Vector2(
                ReadF32(data, 0, "vec2"),
                ReadF32(data, 4, "vec2"))),
            UiValueKind.Vec3 => new UiValue.Vec3(new Vector3(
                ReadF32(data, 0, "vec3"),
                ReadF32(data, 4, "vec3"),
                ReadF32(data, 8, "vec3"))),
            _ => new UiValue.Vec4(new Vector4(
                ReadF32(data, 0, "vec4"),
                ReadF32(data, 4, "vec4"),
                ReadF32(data, 8, "vec4"),
                ReadF32(data, 12, "vec4"))),
        };
    }

    private static int ValueBytesOf(UiValueKind kind) => kind switch
    {
        UiValueKind.None => 0,
        UiValueKind.Boolean => 1,
        UiValueKind.Integer or UiValueKind.Number or UiValueKind.Text
            or UiValueKind.CollectionKeys or UiValueKind.Vec2 => 8,
        UiValueKind.Vec3 => 12,
        UiValueKind.Color or UiValueKind.AssetId or UiValueKind.Vec4 => 16,
        UiValueKind.CollectionKey => CollectionKeyBytes,
        _ => throw Malformed($"unknown value kind {(uint)kind}"),
    };

    private static ImmutableArray<UiCollectionKey> ReadCollectionKeys(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> reference)
    {
        uint offset = ReadU32(reference, 0);
        uint count = ReadU32(reference, 4);
        if (count > MaxListCount)
            throw Malformed($"a collection-key list of {count} is longer than the ABI allows");
        ReadOnlySpan<byte> bytes = ArenaSlice(
            message,
            envelope,
            "collection-key list",
            offset,
            count * (uint)CollectionKeyBytes,
            MessageAlign);
        ImmutableArray<UiCollectionKey>.Builder keys =
            ImmutableArray.CreateBuilder<UiCollectionKey>((int)count);
        for (int index = 0; index < count; index++)
        {
            keys.Add(ReadCollectionKey(
                message,
                envelope,
                bytes.Slice(index * CollectionKeyBytes, CollectionKeyBytes)));
        }
        return keys.MoveToImmutable();
    }

    private static UiCollectionKey ReadCollectionKey(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> record)
    {
        var kind = (UiCollectionKeyKind)ReadEnum(
            record,
            0,
            (uint)UiCollectionKeyKind.Text,
            "collection key kind");
        long integer = (long)ReadU64(record, 8);
        string text = ReadText(message, envelope, record.Slice(16, 8));
        if (kind == UiCollectionKeyKind.Integer && text.Length != 0)
            throw Malformed("an integer collection key carries no text");
        if (kind == UiCollectionKeyKind.Text && integer != 0)
            throw Malformed("a text collection key carries no integer");
        return new UiCollectionKey(kind, integer, text);
    }

    private static UiActionReadError? ReadReadError(ReadOnlySpan<byte> option)
    {
        if (!ReadPresence(option, "read error"))
        {
            RequireZero(option.Slice(8, 24), "absent read error");
            return null;
        }
        ReadOnlySpan<byte> union = option.Slice(8, 24);
        var kind = (UiActionReadErrorKind)ReadEnum(
            union,
            0,
            (uint)UiActionReadErrorKind.CursorOverrun,
            "read error kind");
        ReadOnlySpan<byte> data = union.Slice(8, 16);
        if (kind == UiActionReadErrorKind.InvalidCursor)
        {
            RequireZero(data, "invalid-cursor payload");
            return UiActionReadError.InvalidCursor.Instance;
        }
        return new UiActionReadError.CursorOverrun(
            new UiActionCursor(ReadU64(data, 0)),
            ReadU64(data, 8));
    }

    private static UiElementId ReadElementId(ReadOnlySpan<byte> record)
    {
        if (ReadU32(record, 12) != 0)
            throw Malformed("element id reserved field is not zero");
        return new UiElementId(ReadU64(record, 0), ReadU32(record, 8));
    }

    private static UiElementId? ReadOptionalElementId(ReadOnlySpan<byte> option)
    {
        if (ReadPresence(option, "element id"))
            return ReadElementId(option.Slice(8, ElementIdBytes));
        RequireZero(option.Slice(8, ElementIdBytes), "absent element id");
        return null;
    }

    private static string ReadText(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> reference)
    {
        ReadOnlySpan<byte> bytes = ArenaSlice(
            message,
            envelope,
            "text",
            ReadU32(reference, 0),
            ReadU32(reference, 4),
            1);
        try
        {
            return RuntimeReferenceGuards.StrictUtf8.GetString(bytes);
        }
        catch (DecoderFallbackException error)
        {
            throw new InvalidDataException("Malformed UI action message: text is not valid UTF-8.", error);
        }
    }

    private static bool ReadPresence(ReadOnlySpan<byte> option, string what)
    {
        uint present = ReadU32(option, 0);
        if (present > 1)
            throw Malformed($"{what} presence flag is {present}");
        if (ReadU32(option, 4) != 0)
            throw Malformed($"{what} reserved field is not zero");
        return present == 1;
    }

    private static bool ReadBool(ReadOnlySpan<byte> source, int offset, string what)
    {
        byte value = source[offset];
        if (value > 1)
            throw Malformed($"{what} is {value}");
        return value == 1;
    }

    private static uint ReadEnum(ReadOnlySpan<byte> source, int offset, uint last, string what)
    {
        uint value = ReadU32(source, offset);
        if (value > last)
            throw Malformed($"unknown {what} {value}");
        return value;
    }

    private static uint ReadMask(ReadOnlySpan<byte> source, int offset, uint bits, string what)
    {
        uint value = ReadU32(source, offset);
        if ((value & ~bits) != 0)
            throw Malformed($"unknown {what} bits in {value}");
        return value;
    }

    private static Mathematics.Color ReadColor(ReadOnlySpan<byte> source)
    {
        float r = ReadColorChannel(source, 0);
        float g = ReadColorChannel(source, 4);
        float b = ReadColorChannel(source, 8);
        float a = ReadColorChannel(source, 12);
        return new Mathematics.Color(r, g, b, a);
    }

    private static float ReadColorChannel(ReadOnlySpan<byte> source, int offset)
    {
        float value = ReadF32(source, offset, "color");
        if (value < 0f || value > 1f)
            throw Malformed("color channel out of range");
        return value;
    }

    private static float ReadF32(ReadOnlySpan<byte> source, int offset, string what)
    {
        float value = BinaryPrimitives.ReadSingleLittleEndian(source.Slice(offset, 4));
        if (!float.IsFinite(value))
            throw Malformed($"{what} is not finite");
        return value;
    }

    private static double ReadF64(ReadOnlySpan<byte> source, int offset, string what)
    {
        double value = BinaryPrimitives.ReadDoubleLittleEndian(source.Slice(offset, 8));
        if (!double.IsFinite(value))
            throw Malformed($"{what} is not finite");
        return value;
    }

    private static uint ReadU32(ReadOnlySpan<byte> source, int offset) =>
        BinaryPrimitives.ReadUInt32LittleEndian(source.Slice(offset, 4));

    private static ulong ReadU64(ReadOnlySpan<byte> source, int offset) =>
        BinaryPrimitives.ReadUInt64LittleEndian(source.Slice(offset, 8));

    private static void RequireZero(ReadOnlySpan<byte> bytes, string what)
    {
        if (bytes.IndexOfAnyExcept((byte)0) >= 0)
            throw Malformed($"{what} has a non-zero inactive field");
    }

    private static InvalidDataException Malformed(string reason) =>
        new($"Malformed UI message: {reason}.");
}
