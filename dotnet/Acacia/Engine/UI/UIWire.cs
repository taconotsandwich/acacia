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
internal static partial class UIWire
{
    private const uint SchemaVersion = UIAbi.Schema;
    private const uint RootKindActionBatch = 2;
    private const uint MaxMessageBytes = 64 * 1024 * 1024;
    private const uint MaxListCount = 1024 * 1024;
    private const int MessageAlign = 8;
    private const int HeaderBytes = 32;
    private const int BatchBytes = 56;
    private const int EventBytes = UIAbi.UIActionEvent.Size;
    private const int ElementIdBytes = 16;
    private const int PointerFactsBytes = UIAbi.UIPointerFacts.Size;
    private const int ValueBytes = 32;
    private const int CollectionKeyBytes = 24;
    private const int PayloadDataOffset = UIAbi.UIActionPayload.Payload;
    private const int PayloadDataBytes = UIAbi.UIActionPayload.Size - PayloadDataOffset;
    private const int ValueDataOffset = 8;
    private const int ValueDataBytes = 24;

    /// <summary>
    /// Decode one ActionBatch message.
    /// </summary>
    /// <exception cref="InvalidDataException">The message is not a well-formed action batch.</exception>
    internal static UIActionEvent ReadEngineUIEvent(ReadOnlySpan<byte> payload, ulong frame, ulong sequence)
    {
        if (payload.Length < EventBytes)
            throw Malformed($"UI action payload {payload.Length} is shorter than {EventBytes} bytes");
        ReadOnlySpan<byte> record = payload[..EventBytes];
        ReadOnlySpan<byte> localArena = payload[EventBytes..];
        var envelope = new Envelope(0, 0, (uint)localArena.Length);
        return ReadEvent(localArena, envelope, record) with { Frame = frame, Sequence = sequence };
    }

    internal static UIActionBatch DecodeActions(ReadOnlySpan<byte> message)
    {
        Envelope envelope = Envelope.Read(message, RootKindActionBatch, BatchBytes);
        ReadOnlySpan<byte> root = message.Slice((int)envelope.RootOffset, BatchBytes);
        UIActionReadError? error = ReadReadError(root.Slice(16, 32));
        ImmutableArray<UIActionEvent> events = ReadEvents(message, envelope, root.Slice(48, 8));
        if (error is not null && events.Length != 0)
            throw Malformed("an action batch that reports an error carries no events");
        return new UIActionBatch(
            new UIActionCursor(ReadU64(root, 0)),
            new UIActionCursor(ReadU64(root, 8)),
            error,
            events
        );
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
                    $"UI message header: unsupported version {schema}; expected {SchemaVersion}."
                );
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
        int align
    )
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

    private static ImmutableArray<UIActionEvent> ReadEvents(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> reference
    )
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
            MessageAlign
        );
        ImmutableArray<UIActionEvent>.Builder events = ImmutableArray.CreateBuilder<UIActionEvent>((int)count);
        for (int index = 0; index < count; index++)
            events.Add(ReadEvent(message, envelope, bytes.Slice(index * EventBytes, EventBytes)));
        return events.MoveToImmutable();
    }

    private static UIActionEvent ReadEvent(ReadOnlySpan<byte> message, Envelope envelope, ReadOnlySpan<byte> record)
    {
        UIEventId @event = (UIEventId)ReadEnum(
            record,
            UIAbi.UIActionEvent.@event,
            (uint)UIEventId.Reset,
            "action event"
        );
        UIEventPhase phase = (UIEventPhase)ReadEnum(
            record,
            UIAbi.UIActionEvent.phase,
            (uint)UIEventPhase.Cancel,
            "action phase"
        );
        var dispatchPhase = (UIDispatchPhase)ReadEnum(
            record,
            UIAbi.UIActionEvent.dispatch_phase,
            (uint)UIDispatchPhase.Bubble,
            "dispatch phase"
        );
        RequireZero(record.Slice(UIAbi.UIActionEvent.reserved, 4), "action record");
        UIActionModifiers modifiers = (UIActionModifiers)ReadMask(
            record,
            UIAbi.UIActionEvent.modifiers,
            0b1111u,
            "action modifiers"
        );
        UIActionPayload payload = ReadPayload(
            message,
            envelope,
            record.Slice(UIAbi.UIActionEvent.payload, UIAbi.UIActionPayload.Size),
            @event,
            phase
        );
        if (
            @event == UIEventId.Pan
            && phase != UIEventPhase.Update
            && payload is UIActionPayload.Pointer pan
            && pan.Facts.Delta != Vector2.Zero
        )
            throw Malformed($"a pan {phase} action reports movement of its own");
        UIElementId? view = ReadOptionalElementId(
            record.Slice(UIAbi.UIActionEvent.collection_view, UIAbi.UIOptionElementId.Size)
        );
        ReadOnlySpan<byte> keyOption = record.Slice(
            UIAbi.UIActionEvent.collection_key,
            UIAbi.UIOptionCollectionKey.Size
        );
        UICollectionKey? key = null;
        if (ReadPresence(keyOption, "collection key"))
            key = ReadCollectionKey(message, envelope, keyOption.Slice(8, CollectionKeyBytes));
        else
            RequireZero(keyOption.Slice(8, CollectionKeyBytes), "absent collection key");
        if ((view is null) != (key is null))
            throw Malformed("an action's collection view and key must both be present or absent");
        return new UIActionEvent(
            ReadU64(record, 0),
            ReadU64(record, 8),
            ReadU64(record, 16),
            ReadElementId(record.Slice(UIAbi.UIActionEvent.source, ElementIdBytes)),
            @event,
            phase,
            modifiers,
            payload,
            ReadText(message, envelope, record.Slice(UIAbi.UIActionEvent.authored_id, UIAbi.UIStringRef.Size)),
            view,
            key
        )
        {
            Origin = ReadElementId(record.Slice(UIAbi.UIActionEvent.origin, ElementIdBytes)),
            Subject = ReadU32(record, UIAbi.UIActionEvent.subject),
            DispatchPhase = dispatchPhase,
        };
    }

    /// <summary>How many payload bytes one variant occupies; the rest is zero.</summary>
    private static int PayloadBytesOf(UIActionPayloadKind kind) =>
        kind switch
        {
            UIActionPayloadKind.None => 0,
            UIActionPayloadKind.Mount => UIAbi.UIActionMount.Size,
            UIActionPayloadKind.Pointer => PointerFactsBytes,
            UIActionPayloadKind.Scroll => UIAbi.UIActionScroll.Size,
            UIActionPayloadKind.Pinch => UIAbi.UIActionPinch.Size,
            UIActionPayloadKind.Focus => UIAbi.UIOptionElementId.Size,
            UIActionPayloadKind.Value => ValueBytes,
            UIActionPayloadKind.Command => UIAbi.UIActionCommand.Size,
            UIActionPayloadKind.Drag => UIAbi.UIActionDrag.Size,
            UIActionPayloadKind.Popup => UIAbi.UIActionPopup.Size,
            UIActionPayloadKind.Wheel => UIAbi.UIActionWheel.Size,
            _ => throw Malformed($"unknown action payload kind {(uint)kind}"),
        };

    private static UIActionPayload ReadPayload(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> union,
        UIEventId @event,
        UIEventPhase phase
    )
    {
        var payloadKind = (UIActionPayloadKind)ReadEnum(
            union,
            0,
            (uint)UIActionPayloadKind.Wheel,
            "action payload kind"
        );
        if (!UIAbi.TryEventPayload((uint)@event, (uint)phase, out uint expected))
            throw Malformed($"no {@event} {phase} action is published");
        if ((uint)payloadKind != expected)
            throw Malformed($"a {@event} {phase} action cannot carry a {payloadKind} payload");
        ReadOnlySpan<byte> data = union.Slice(PayloadDataOffset, PayloadDataBytes);
        RequireZero(data[PayloadBytesOf(payloadKind)..], "action payload");
        return payloadKind switch
        {
            UIActionPayloadKind.None => new UIActionPayload.None(),
            UIActionPayloadKind.Mount => new UIActionPayload.Mount(ReadU32(data, 0)),
            UIActionPayloadKind.Pointer => new UIActionPayload.Pointer(ReadPointerFacts(data)),
            UIActionPayloadKind.Scroll => new UIActionPayload.Scroll(
                new Vector2(ReadF32(data, 0, "scroll delta"), ReadF32(data, 4, "scroll delta"))
            ),
            UIActionPayloadKind.Pinch => ReadPinch(data),
            UIActionPayloadKind.Focus => new UIActionPayload.Focus(ReadOptionalElementId(data.Slice(0, 24))),
            UIActionPayloadKind.Value => new UIActionPayload.Value(
                ReadValue(message, envelope, data.Slice(0, ValueBytes))
            ),
            UIActionPayloadKind.Command => ReadCommand(message, envelope, data.Slice(0, UIAbi.UIActionCommand.Size)),
            UIActionPayloadKind.Drag => ReadDrag(message, envelope, data.Slice(0, UIAbi.UIActionDrag.Size)),
            UIActionPayloadKind.Wheel => ReadWheel(data),
            UIActionPayloadKind.Popup => new UIActionPayload.Popup(
                ReadElementId(data.Slice(UIAbi.UIActionPopup.popup, ElementIdBytes)),
                (UIPopupReason)ReadEnum(data, UIAbi.UIActionPopup.reason, (uint)UIPopupReason.Replaced, "popup reason")
            ),
            _ => throw Malformed($"unknown action payload kind {(uint)payloadKind}"),
        };
    }

    private static UIActionPayload ReadWheel(ReadOnlySpan<byte> data)
    {
        RequireZero(data.Slice(UIAbi.UIActionWheel.reserved, 4), "wheel payload");
        return new UIActionPayload.Wheel(
            ReadPointerFacts(data.Slice(UIAbi.UIActionWheel.facts, PointerFactsBytes)),
            new Vector2(
                ReadF32(data, UIAbi.UIActionWheel.delta_x, "wheel delta"),
                ReadF32(data, UIAbi.UIActionWheel.delta_y, "wheel delta")
            ),
            (UIWheelDeltaMode)ReadEnum(
                data,
                UIAbi.UIActionWheel.delta_mode,
                (uint)UIWheelDeltaMode.Page,
                "wheel delta mode"
            )
        );
    }

    private static UIActionPayload ReadPinch(ReadOnlySpan<byte> data)
    {
        float scale = ReadF32(data, 8, "pinch scale");
        if (scale <= 0.0f)
            throw Malformed("pinch scale is not positive");
        return new UIActionPayload.Pinch(
            new Vector2(ReadF32(data, 0, "pinch center"), ReadF32(data, 4, "pinch center")),
            scale,
            ReadF32(data, 12, "pinch rotation")
        );
    }

    private static UIActionPayload ReadCommand(ReadOnlySpan<byte> message, Envelope envelope, ReadOnlySpan<byte> record)
    {
        UIValue? argument = null;
        ReadOnlySpan<byte> option = record.Slice(8, 40);
        if (ReadPresence(option, "command argument"))
            argument = ReadValue(message, envelope, option.Slice(8, ValueBytes));
        else
            RequireZero(option.Slice(8, ValueBytes), "absent command argument");
        return new UIActionPayload.Command(new UIActionId(ReadU32(record, 0)), argument);
    }

    private static UIActionPayload ReadDrag(ReadOnlySpan<byte> message, Envelope envelope, ReadOnlySpan<byte> record)
    {
        return new UIActionPayload.Drag(
            ReadElementId(record.Slice(UIAbi.UIActionDrag.source, ElementIdBytes)),
            ReadOptionalElementId(record.Slice(UIAbi.UIActionDrag.target, UIAbi.UIOptionElementId.Size)),
            ReadPointerFacts(record.Slice(UIAbi.UIActionDrag.facts, PointerFactsBytes)),
            ReadValue(message, envelope, record.Slice(UIAbi.UIActionDrag.value, ValueBytes))
        );
    }

    private static UIPointerFacts ReadPointerFacts(ReadOnlySpan<byte> record)
    {
        float pressure = ReadF32(record, UIAbi.UIPointerFacts.pressure, "pointer pressure");
        if (pressure < 0.0f || pressure > 1.0f)
            throw Malformed("pointer pressure is outside [0, 1]");
        return new UIPointerFacts(
            ReadU64(record, 0),
            (UIPointerType)ReadEnum(record, 8, (uint)UIPointerType.Ray, "pointer type"),
            (UIPointerButton)ReadEnum(record, 12, (uint)UIPointerButton.Forward, "pointer button"),
            (UIPointerButtons)ReadMask(record, 16, UIAbi.UIPointerButtons.AllBits, "pointer buttons"),
            new Vector2(ReadF32(record, 20, "pointer position"), ReadF32(record, 24, "pointer position")),
            new Vector2(ReadF32(record, 28, "pointer delta"), ReadF32(record, 32, "pointer delta")),
            pressure,
            ReadU32(record, UIAbi.UIPointerFacts.click_count)
        );
    }

    private static UIValue ReadValue(ReadOnlySpan<byte> message, Envelope envelope, ReadOnlySpan<byte> union)
    {
        var kind = (UIValueKind)ReadEnum(union, 0, (uint)UIValueKind.Vec4, "value kind");
        ReadOnlySpan<byte> data = union.Slice(ValueDataOffset, ValueDataBytes);
        RequireZero(data[ValueBytesOf(kind)..], "value payload");
        return kind switch
        {
            UIValueKind.None => UIValue.None.Instance,
            UIValueKind.Boolean => new UIValue.Boolean(ReadBool(data, 0, "boolean value")),
            UIValueKind.Integer => new UIValue.Integer((long)ReadU64(data, 0)),
            UIValueKind.Number => new UIValue.Number(ReadF64(data, 0, "number value")),
            UIValueKind.Text => new UIValue.Text(ReadText(message, envelope, data.Slice(0, 8))),
            UIValueKind.Color => new UIValue.Color(ReadColor(data)),
            // Asset identifiers cross the boundary as RFC 4122 big-endian bytes,
            // the same convention UICanvas uses for a document id.
            UIValueKind.AssetId => new UIValue.AssetId(UuidConvert.FromBigEndian(data.Slice(0, 16))),
            UIValueKind.CollectionKey => new UIValue.CollectionKey(
                ReadCollectionKey(message, envelope, data.Slice(0, CollectionKeyBytes))
            ),
            UIValueKind.CollectionKeys => new UIValue.CollectionKeys(
                ReadCollectionKeys(message, envelope, data.Slice(0, 8))
            ),
            UIValueKind.Vec2 => new UIValue.Vec2(new Vector2(ReadF32(data, 0, "vec2"), ReadF32(data, 4, "vec2"))),
            UIValueKind.Vec3 => new UIValue.Vec3(
                new Vector3(ReadF32(data, 0, "vec3"), ReadF32(data, 4, "vec3"), ReadF32(data, 8, "vec3"))
            ),
            _ => new UIValue.Vec4(
                new Vector4(
                    ReadF32(data, 0, "vec4"),
                    ReadF32(data, 4, "vec4"),
                    ReadF32(data, 8, "vec4"),
                    ReadF32(data, 12, "vec4")
                )
            ),
        };
    }

    private static int ValueBytesOf(UIValueKind kind) =>
        kind switch
        {
            UIValueKind.None => 0,
            UIValueKind.Boolean => 1,
            UIValueKind.Integer
            or UIValueKind.Number
            or UIValueKind.Text
            or UIValueKind.CollectionKeys
            or UIValueKind.Vec2 => 8,
            UIValueKind.Vec3 => 12,
            UIValueKind.Color or UIValueKind.AssetId or UIValueKind.Vec4 => 16,
            UIValueKind.CollectionKey => CollectionKeyBytes,
            _ => throw Malformed($"unknown value kind {(uint)kind}"),
        };

    private static ImmutableArray<UICollectionKey> ReadCollectionKeys(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> reference
    )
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
            MessageAlign
        );
        ImmutableArray<UICollectionKey>.Builder keys = ImmutableArray.CreateBuilder<UICollectionKey>((int)count);
        for (int index = 0; index < count; index++)
        {
            keys.Add(ReadCollectionKey(message, envelope, bytes.Slice(index * CollectionKeyBytes, CollectionKeyBytes)));
        }
        return keys.MoveToImmutable();
    }

    private static UICollectionKey ReadCollectionKey(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> record
    )
    {
        var kind = (UICollectionKeyKind)ReadEnum(record, 0, (uint)UICollectionKeyKind.Text, "collection key kind");
        long integer = (long)ReadU64(record, 8);
        string text = ReadText(message, envelope, record.Slice(16, 8));
        if (kind == UICollectionKeyKind.Integer && text.Length != 0)
            throw Malformed("an integer collection key carries no text");
        if (kind == UICollectionKeyKind.Text && integer != 0)
            throw Malformed("a text collection key carries no integer");
        return new UICollectionKey(kind, integer, text);
    }

    private static UIActionReadError? ReadReadError(ReadOnlySpan<byte> option)
    {
        if (!ReadPresence(option, "read error"))
        {
            RequireZero(option.Slice(8, 24), "absent read error");
            return null;
        }
        ReadOnlySpan<byte> union = option.Slice(8, 24);
        var kind = (UIActionReadErrorKind)ReadEnum(
            union,
            0,
            (uint)UIActionReadErrorKind.CursorOverrun,
            "read error kind"
        );
        ReadOnlySpan<byte> data = union.Slice(8, 16);
        if (kind == UIActionReadErrorKind.InvalidCursor)
        {
            RequireZero(data, "invalid-cursor payload");
            return UIActionReadError.InvalidCursor.Instance;
        }
        return new UIActionReadError.CursorOverrun(new UIActionCursor(ReadU64(data, 0)), ReadU64(data, 8));
    }

    private static UIElementId ReadElementId(ReadOnlySpan<byte> record)
    {
        if (ReadU32(record, 12) != 0)
            throw Malformed("element id reserved field is not zero");
        return new UIElementId(ReadU64(record, 0), ReadU32(record, 8));
    }

    private static UIElementId? ReadOptionalElementId(ReadOnlySpan<byte> option)
    {
        if (ReadPresence(option, "element id"))
            return ReadElementId(option.Slice(8, ElementIdBytes));
        RequireZero(option.Slice(8, ElementIdBytes), "absent element id");
        return null;
    }

    private static string ReadText(ReadOnlySpan<byte> message, Envelope envelope, ReadOnlySpan<byte> reference)
    {
        ReadOnlySpan<byte> bytes = ArenaSlice(
            message,
            envelope,
            "text",
            ReadU32(reference, 0),
            ReadU32(reference, 4),
            1
        );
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

    private static InvalidDataException Malformed(string reason) => new($"Malformed UI message: {reason}.");
}
