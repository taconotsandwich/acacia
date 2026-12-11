using System.Buffers.Binary;
using System.Text;

namespace Acacia.Engine.UI;

internal static partial class UiWire
{
    /// <summary>
    /// Read one property value out of a message.
    ///
    /// The value keeps what it points at in an arena of its own, the records
    /// first and their text after, with every reference rewritten to that
    /// arena. A value read back is therefore shaped like one a script built,
    /// and can be written again as it stands.
    /// </summary>
    private static UiPropertyValue ReadPropertyValue(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> record)
    {
        var kind = (UiPropertyValueKind)ReadEnum(
            record, 0, UiAbi.UiPropertyValue.Vec4, "property value kind");
        if (!UiPropertyValueLayout.TryPayloadBytes(kind, out int used))
            throw Malformed($"unsupported control property value kind {kind}");
        RequireZero(record[4..UiAbi.UiPropertyValue.Payload], "property value reserved bytes");
        ReadOnlySpan<byte> wire = record[UiAbi.UiPropertyValue.Payload..];
        RequireZero(wire[used..], "property value payload");
        byte[] payload = wire[..used].ToArray();
        if (UiPropertyValueLayout.Of(kind) is not { } layout)
            return UiPropertyValue.FromWire(kind, payload, null);

        Span<byte> reference = payload.AsSpan(layout.Reference, UiAbi.UiSliceRef.Size);
        uint count = ReadU32(reference, 4);
        if (!layout.PointsAtText && count > MaxListCount)
            throw Malformed($"a property value list of {count} is longer than the ABI allows");
        ReadOnlySpan<byte> records = ArenaSlice(
            message,
            envelope,
            "property value",
            ReadU32(reference, 0),
            checked(count * (uint)layout.RecordBytes),
            layout.Align);
        if (layout.PointsAtText)
            RequireUtf8(records);

        int size = records.Length;
        if (layout.Text != UiPropertyValueLayout.NoText)
        {
            for (int at = layout.Text; at < records.Length; at += layout.RecordBytes)
                size = checked(size + (int)ReadU32(records, at + 4));
        }
        byte[] arena = new byte[size];
        records.CopyTo(arena);
        BinaryPrimitives.WriteUInt32LittleEndian(reference, 0);
        if (layout.Text != UiPropertyValueLayout.NoText)
        {
            int next = records.Length;
            for (int at = layout.Text; at < records.Length; at += layout.RecordBytes)
            {
                Span<byte> text = arena.AsSpan(at, UiAbi.UiStringRef.Size);
                ReadOnlySpan<byte> bytes = ArenaSlice(
                    message, envelope, "property value text", ReadU32(text, 0), ReadU32(text, 4), 1);
                RequireUtf8(bytes);
                bytes.CopyTo(arena.AsSpan(next));
                BinaryPrimitives.WriteUInt32LittleEndian(text, bytes.IsEmpty ? 0 : (uint)next);
                next += bytes.Length;
            }
        }
        return UiPropertyValue.FromWire(kind, payload, arena);
    }

    private static void RequireUtf8(ReadOnlySpan<byte> bytes)
    {
        try
        {
            RuntimeReferenceGuards.StrictUtf8.GetCharCount(bytes);
        }
        catch (DecoderFallbackException error)
        {
            throw new InvalidDataException("Malformed UI message: text is not valid UTF-8.", error);
        }
    }
}
