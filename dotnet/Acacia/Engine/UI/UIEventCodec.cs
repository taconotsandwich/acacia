using System.Buffers;
using System.Buffers.Binary;
using System.Numerics;
using System.Text;

namespace Acacia.Engine.UI;

/// <summary>
/// Validated binary encoding and decoding of <see cref="UIEvent"/> matching the 168-byte
/// <see cref="FfiUIEvent"/> header struct and trailing payload defined by
/// <c>acacia_ui_api::event_codec</c>.
/// </summary>
internal static class UIEventCodec
{
    internal const int HeaderSize = 168;

    private const byte FlagBubbles = 1 << 0;
    private const byte FlagCancelable = 1 << 1;
    private const byte FlagComposed = 1 << 2;
    private const byte FlagIsTrusted = 1 << 3;
    private const byte FlagToggleIsOpen = 1 << 4;
    private const byte FlagCommandHasArg = 1 << 5;
    private const byte FlagDefaultPrevented = 1 << 6;
    private const byte FlagMask =
        FlagBubbles
        | FlagCancelable
        | FlagComposed
        | FlagIsTrusted
        | FlagToggleIsOpen
        | FlagCommandHasArg
        | FlagDefaultPrevented;

    private const byte DetailNone = 0;
    private const byte DetailPointer = 1;
    private const byte DetailKeyboard = 2;
    private const byte DetailFocus = 3;
    private const byte DetailInput = 4;
    private const byte DetailWheel = 5;
    private const byte DetailDrag = 6;
    private const byte DetailToggle = 7;
    private const byte DetailCommand = 8;
    private const byte DetailScroll = 9;

    private const byte KeyNone = 0;
    private const byte KeyInteger = 1;
    private const byte KeyText = 2;

    private static readonly UTF8Encoding StrictUtf8 = new(
        encoderShouldEmitUTF8Identifier: false,
        throwOnInvalidBytes: true
    );

    internal static UIEvent Read(ReadOnlySpan<byte> bytes, ulong? frameOverride = null, ulong? sequenceOverride = null)
    {
        if (bytes.Length > UIValueCodec.MaxCodecBytes)
            throw new InvalidDataException("UI event payload exceeded size limit.");
        if (bytes.Length < HeaderSize)
            throw new InvalidDataException($"UI event payload {bytes.Length} is shorter than {HeaderSize} bytes.");

        ReadOnlySpan<byte> header = bytes[..HeaderSize];
        ReadOnlySpan<byte> tail = bytes[HeaderSize..];

        if (GetU32(header, 164) != 0)
            throw new InvalidDataException("FfiUIEvent reserved field must be zero.");

        byte flags = header[160];
        if ((flags & ~FlagMask) != 0)
            throw new InvalidDataException($"Invalid FfiUIEvent flags 0x{flags:x2}.");

        uint rawPhase = header[161];
        if (rawPhase > (uint)UIDispatchPhase.Bubble)
            throw new InvalidDataException($"Invalid UIDispatchPhase {rawPhase}.");
        var dispatchPhase = (UIDispatchPhase)rawPhase;

        uint modBits = GetU32(header, 88);
        if ((modBits & ~0x0Fu) != 0)
            throw new InvalidDataException($"Invalid UIActionModifiers 0x{modBits:x8}.");
        var modifiers = (UIActionModifiers)modBits;

        var canvas = new Entity(GetU64(header, 16));
        var target = new Element(canvas, new Entity(GetU64(header, 0)));
        var currentTarget = new Element(canvas, new Entity(GetU64(header, 8)));
        ulong frame = frameOverride ?? GetU64(header, 24);
        ulong sequence = sequenceOverride ?? GetU64(header, 32);
        ulong window = GetU64(header, 40);
        Element? collectionView = ReadOptionalElement(canvas, GetU64(header, 48));
        uint subject = GetU32(header, 92);

        string eventType = SliceTailString(tail, GetU32(header, 96), GetU32(header, 100));
        string authoredId = SliceTailString(tail, GetU32(header, 104), GetU32(header, 108));

        UICollectionKey? collectionKey = header[163] switch
        {
            KeyNone => null,
            KeyInteger => new UICollectionKey(UICollectionKeyKind.Integer, GetI64(header, 56), string.Empty),
            KeyText => new UICollectionKey(
                UICollectionKeyKind.Text,
                0,
                SliceTailString(tail, GetU32(header, 112), GetU32(header, 116))
            ),
            var other => throw new InvalidDataException($"Invalid collection_key_kind {other}."),
        };

        uint detailOff = GetU32(header, 120);
        uint detailLen = GetU32(header, 124);
        byte detailKind = header[162];

        Vector2? scrollDelta =
            detailKind == DetailScroll ? new Vector2(GetF32(header, 128), GetF32(header, 132)) : null;

        var init = new UIEventInit(
            EventType: eventType,
            Target: target,
            CurrentTarget: currentTarget,
            DispatchPhase: dispatchPhase,
            Bubbles: (flags & FlagBubbles) != 0,
            Cancelable: (flags & FlagCancelable) != 0,
            Composed: (flags & FlagComposed) != 0,
            IsTrusted: (flags & FlagIsTrusted) != 0,
            Frame: frame,
            Sequence: sequence,
            Window: window,
            Modifiers: modifiers,
            AuthoredId: authoredId,
            CollectionView: collectionView,
            CollectionKey: collectionKey,
            Subject: subject,
            ScrollDelta: scrollDelta
        );

        UIEvent decoded = detailKind switch
        {
            DetailNone or DetailScroll => new UIEvent(in init),
            DetailPointer => ReadPointerEvent(in init, header),
            DetailKeyboard => ReadKeyboardEvent(in init, header, tail, detailOff, detailLen),
            DetailFocus => new FocusEvent(in init, ReadOptionalElement(canvas, GetU64(header, 72))),
            DetailInput => new InputEvent(
                in init,
                (UIPropertyId)GetU32(header, 152),
                UIValueCodec.DecodeValue(SliceTail(tail, detailOff, detailLen))
            ),
            DetailWheel => ReadWheelEvent(in init, header),
            DetailDrag => new DragEvent(
                in init,
                new Element(canvas, new Entity(GetU64(header, 72))),
                ReadOptionalElement(canvas, GetU64(header, 80)),
                GetF32(header, 128),
                GetF32(header, 132),
                UIValueCodec.DecodeValue(SliceTail(tail, detailOff, detailLen))
            ),
            DetailToggle => ReadToggleEvent(in init, canvas, header, flags),
            DetailCommand => new CommandEvent(
                in init,
                new UIActionId(GetU32(header, 152)),
                (flags & FlagCommandHasArg) != 0
                    ? UIValueCodec.DecodeValue(SliceTail(tail, detailOff, detailLen))
                    : null
            ),
            var other => throw new InvalidDataException($"Invalid FfiUIEvent detail_kind {other}."),
        };

        if ((flags & FlagDefaultPrevented) != 0)
            decoded.BeginDispatch(passive: false, outcome: UIEvent.Canceled);

        return decoded;
    }

    internal static byte[] Write(UIEvent uiEvent)
    {
        ArgumentNullException.ThrowIfNull(uiEvent);
        Span<byte> header = stackalloc byte[HeaderSize];
        header.Clear();
        var tail = new ArrayBufferWriter<byte>(64);

        PutU64(header, 0, uiEvent.Target?.Inner.Bits ?? 0UL);
        PutU64(header, 8, uiEvent.CurrentTarget?.Inner.Bits ?? 0UL);
        PutU64(header, 16, uiEvent.Target?.Canvas.Bits ?? 0UL);
        PutU64(header, 24, uiEvent.Frame);
        PutU64(header, 32, uiEvent.Sequence);
        PutU64(header, 40, uiEvent.Window);
        PutU64(header, 48, uiEvent.CollectionView?.Inner.Bits ?? 0UL);

        byte colKeyKind;
        if (uiEvent.CollectionKey is not { } key)
        {
            colKeyKind = KeyNone;
        }
        else if (key.Kind == UICollectionKeyKind.Integer)
        {
            colKeyKind = KeyInteger;
            PutI64(header, 56, key.Integer);
        }
        else
        {
            colKeyKind = KeyText;
            var (off, len) = PushTailString(tail, key.Text ?? string.Empty);
            PutU32(header, 112, off);
            PutU32(header, 116, len);
        }

        PutU32(header, 88, (uint)uiEvent.Modifiers);
        PutU32(header, 92, uiEvent.Subject);

        var (typeOff, typeLen) = PushTailString(tail, uiEvent.EventType);
        PutU32(header, 96, typeOff);
        PutU32(header, 100, typeLen);

        var (authOff, authLen) = PushTailString(tail, uiEvent.AuthoredId);
        PutU32(header, 104, authOff);
        PutU32(header, 108, authLen);

        byte flags = 0;
        if (uiEvent.Bubbles)
            flags |= FlagBubbles;
        if (uiEvent.Cancelable)
            flags |= FlagCancelable;
        if (uiEvent.Composed)
            flags |= FlagComposed;
        if (uiEvent.IsTrusted)
            flags |= FlagIsTrusted;
        if (uiEvent.DefaultPrevented)
            flags |= FlagDefaultPrevented;

        byte detailKind = WriteDetail(uiEvent, header, tail, ref flags);
        header[160] = flags;
        header[161] = (byte)uiEvent.DispatchPhase;
        header[162] = detailKind;
        header[163] = colKeyKind;
        PutU32(header, 164, 0);

        byte[] output = new byte[HeaderSize + tail.WrittenCount];
        header.CopyTo(output);
        tail.WrittenSpan.CopyTo(output.AsSpan(HeaderSize));
        return output;
    }

    private static byte WriteDetail(UIEvent uiEvent, Span<byte> header, ArrayBufferWriter<byte> tail, ref byte flags)
    {
        switch (uiEvent)
        {
            case PointerEvent ptr:
                PutU64(header, 64, ptr.PointerId);
                PutF32(header, 128, ptr.ClientX);
                PutF32(header, 132, ptr.ClientY);
                PutF32(header, 136, ptr.MovementX);
                PutF32(header, 140, ptr.MovementY);
                PutF32(header, 144, ptr.Pressure);
                PutU32(header, 148, (uint)ptr.Buttons);
                PutU32(header, 152, ptr.ClickCount);
                PutU32(header, 156, (uint)ptr.PointerType | ((uint)ptr.Button << 8));
                return DetailPointer;
            case KeyboardEvent kb:
                var (kOff, kLen) = PushTailString(tail, kb.Key);
                PutU32(header, 120, kOff);
                PutU32(header, 124, kLen);
                uint kbFlags =
                    (kb.ShiftKey ? 1u : 0u)
                    | (kb.CtrlKey ? 2u : 0u)
                    | (kb.AltKey ? 4u : 0u)
                    | (kb.MetaKey ? 8u : 0u)
                    | (kb.Repeat ? 16u : 0u);
                PutU32(header, 148, kbFlags);
                return DetailKeyboard;
            case FocusEvent focus:
                PutU64(header, 72, focus.RelatedTarget?.Inner.Bits ?? 0UL);
                return DetailFocus;
            case InputEvent input:
                var (iOff, iLen) = PushTailBytes(tail, UIValueCodec.EncodeValue(input.Value));
                PutU32(header, 120, iOff);
                PutU32(header, 124, iLen);
                PutU32(header, 152, (uint)input.Property);
                return DetailInput;
            case WheelEvent wheel:
                PutF32(header, 128, wheel.ClientX);
                PutF32(header, 132, wheel.ClientY);
                PutF32(header, 136, wheel.DeltaX);
                PutF32(header, 140, wheel.DeltaY);
                PutU32(header, 152, (uint)wheel.DeltaMode);
                return DetailWheel;
            case DragEvent drag:
                PutU64(header, 72, drag.Source.Inner.Bits);
                PutU64(header, 80, drag.DropTarget?.Inner.Bits ?? 0UL);
                PutF32(header, 128, drag.ClientX);
                PutF32(header, 132, drag.ClientY);
                var (dOff, dLen) = PushTailBytes(tail, UIValueCodec.EncodeValue(drag.Value));
                PutU32(header, 120, dOff);
                PutU32(header, 124, dLen);
                return DetailDrag;
            case ToggleEvent toggle:
                PutU64(header, 72, toggle.Popup.Inner.Bits);
                if (toggle.IsOpen)
                    flags |= FlagToggleIsOpen;
                PutU32(header, 152, (uint)toggle.Reason);
                return DetailToggle;
            case CommandEvent cmd:
                PutU32(header, 152, cmd.Command.Value);
                if (cmd.Argument is not null)
                {
                    flags |= FlagCommandHasArg;
                    var (cOff, cLen) = PushTailBytes(tail, UIValueCodec.EncodeValue(cmd.Argument));
                    PutU32(header, 120, cOff);
                    PutU32(header, 124, cLen);
                }
                return DetailCommand;
            default:
                if (uiEvent.ScrollDelta is { } scroll)
                {
                    PutF32(header, 128, scroll.X);
                    PutF32(header, 132, scroll.Y);
                    return DetailScroll;
                }
                return DetailNone;
        }
    }

    private static PointerEvent ReadPointerEvent(in UIEventInit init, ReadOnlySpan<byte> header)
    {
        uint packed = GetU32(header, 156);
        uint rawType = packed & 0xFFu;
        uint rawButton = (packed >> 8) & 0xFFu;
        if (rawType > (uint)UIPointerType.Ray)
            throw new InvalidDataException($"Invalid UIPointerType {rawType}.");
        if (rawButton > (uint)UIPointerButton.Forward)
            throw new InvalidDataException($"Invalid UIPointerButton {rawButton}.");
        uint buttonsBits = GetU32(header, 148);
        if ((buttonsBits & ~0x1Fu) != 0)
            throw new InvalidDataException($"Invalid UIPointerButtons 0x{buttonsBits:x8}.");

        var facts = new UIPointerFacts(
            Pointer: GetU64(header, 64),
            PointerType: (UIPointerType)rawType,
            Button: (UIPointerButton)rawButton,
            Buttons: (UIPointerButtons)buttonsBits,
            Window: new Vector2(GetF32(header, 128), GetF32(header, 132)),
            Delta: new Vector2(GetF32(header, 136), GetF32(header, 140)),
            Pressure: GetF32(header, 144),
            ClickCount: GetU32(header, 152)
        );
        return new PointerEvent(in init, in facts);
    }

    private static KeyboardEvent ReadKeyboardEvent(
        in UIEventInit init,
        ReadOnlySpan<byte> header,
        ReadOnlySpan<byte> tail,
        uint detailOff,
        uint detailLen
    )
    {
        string key = SliceTailString(tail, detailOff, detailLen);
        uint kbFlags = GetU32(header, 148);
        return new KeyboardEvent(
            in init,
            key,
            shiftKey: (kbFlags & 1u) != 0,
            ctrlKey: (kbFlags & 2u) != 0,
            altKey: (kbFlags & 4u) != 0,
            metaKey: (kbFlags & 8u) != 0,
            repeat: (kbFlags & 16u) != 0
        );
    }

    private static WheelEvent ReadWheelEvent(in UIEventInit init, ReadOnlySpan<byte> header)
    {
        uint rawMode = GetU32(header, 152);
        if (rawMode > (uint)UIWheelDeltaMode.Page)
            throw new InvalidDataException($"Invalid UIWheelDeltaMode {rawMode}.");
        return new WheelEvent(
            in init,
            deltaX: GetF32(header, 136),
            deltaY: GetF32(header, 140),
            deltaMode: (UIWheelDeltaMode)rawMode,
            clientX: GetF32(header, 128),
            clientY: GetF32(header, 132)
        );
    }

    private static ToggleEvent ReadToggleEvent(
        in UIEventInit init,
        Entity canvas,
        ReadOnlySpan<byte> header,
        byte flags
    )
    {
        uint rawReason = GetU32(header, 152);
        if (rawReason > (uint)UIPopupReason.Replaced)
            throw new InvalidDataException($"Invalid UIPopupReason {rawReason}.");
        return new ToggleEvent(
            in init,
            new Element(canvas, new Entity(GetU64(header, 72))),
            isOpen: (flags & FlagToggleIsOpen) != 0,
            reason: (UIPopupReason)rawReason
        );
    }

    private static Element? ReadOptionalElement(Entity canvas, ulong bits) =>
        bits == 0 ? null : new Element(canvas, new Entity(bits));

    private static ReadOnlySpan<byte> SliceTail(ReadOnlySpan<byte> tail, uint offset, uint length)
    {
        if (length == 0)
        {
            if (offset != 0)
                throw new InvalidDataException("Empty tail slice must have zero offset.");
            return ReadOnlySpan<byte>.Empty;
        }
        ulong end = (ulong)offset + length;
        if (end > (ulong)tail.Length)
            throw new InvalidDataException("UI event tail slice out of bounds.");
        return tail.Slice((int)offset, (int)length);
    }

    private static string SliceTailString(ReadOnlySpan<byte> tail, uint offset, uint length)
    {
        ReadOnlySpan<byte> raw = SliceTail(tail, offset, length);
        if (raw.IsEmpty)
            return string.Empty;
        try
        {
            return StrictUtf8.GetString(raw);
        }
        catch (DecoderFallbackException ex)
        {
            throw new InvalidDataException("UI event tail contains invalid UTF-8.", ex);
        }
    }

    private static (uint Offset, uint Length) PushTailString(ArrayBufferWriter<byte> tail, string value)
    {
        if (string.IsNullOrEmpty(value))
            return (0, 0);
        int byteCount = StrictUtf8.GetByteCount(value);
        if (HeaderSize + (long)tail.WrittenCount + byteCount > UIValueCodec.MaxCodecBytes)
            throw new ArgumentException("UI event payload exceeded maximum size.");
        uint offset = (uint)tail.WrittenCount;
        Span<byte> dest = tail.GetSpan(byteCount)[..byteCount];
        StrictUtf8.GetBytes(value, dest);
        tail.Advance(byteCount);
        return (offset, (uint)byteCount);
    }

    private static (uint Offset, uint Length) PushTailBytes(ArrayBufferWriter<byte> tail, ReadOnlySpan<byte> bytes)
    {
        if (bytes.IsEmpty)
            return (0, 0);
        if (HeaderSize + (long)tail.WrittenCount + bytes.Length > UIValueCodec.MaxCodecBytes)
            throw new ArgumentException("UI event payload exceeded maximum size.");
        uint offset = (uint)tail.WrittenCount;
        Span<byte> dest = tail.GetSpan(bytes.Length)[..bytes.Length];
        bytes.CopyTo(dest);
        tail.Advance(bytes.Length);
        return (offset, (uint)bytes.Length);
    }

    private static ulong GetU64(ReadOnlySpan<byte> buf, int offset) =>
        BinaryPrimitives.ReadUInt64LittleEndian(buf.Slice(offset, 8));

    private static long GetI64(ReadOnlySpan<byte> buf, int offset) =>
        BinaryPrimitives.ReadInt64LittleEndian(buf.Slice(offset, 8));

    private static uint GetU32(ReadOnlySpan<byte> buf, int offset) =>
        BinaryPrimitives.ReadUInt32LittleEndian(buf.Slice(offset, 4));

    private static float GetF32(ReadOnlySpan<byte> buf, int offset)
    {
        float value = BinaryPrimitives.ReadSingleLittleEndian(buf.Slice(offset, 4));
        if (!float.IsFinite(value))
            throw new InvalidDataException("UI event contains non-finite float.");
        return value;
    }

    private static void PutU64(Span<byte> buf, int offset, ulong value) =>
        BinaryPrimitives.WriteUInt64LittleEndian(buf.Slice(offset, 8), value);

    private static void PutI64(Span<byte> buf, int offset, long value) =>
        BinaryPrimitives.WriteInt64LittleEndian(buf.Slice(offset, 8), value);

    private static void PutU32(Span<byte> buf, int offset, uint value) =>
        BinaryPrimitives.WriteUInt32LittleEndian(buf.Slice(offset, 4), value);

    private static void PutF32(Span<byte> buf, int offset, float value)
    {
        if (!float.IsFinite(value))
            throw new ArgumentException("UI event float must be finite.");
        BinaryPrimitives.WriteSingleLittleEndian(buf.Slice(offset, 4), value);
    }
}
