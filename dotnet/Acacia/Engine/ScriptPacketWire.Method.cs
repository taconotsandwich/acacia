using System.Buffers.Binary;

namespace Acacia.Engine;

internal readonly record struct ScriptDispatchMethodEntry(
    ulong GcHandle, ulong EntityBits, ulong TypeId, ulong AttachmentIdentity,
    ulong MethodId, uint ArgumentsOffset, uint ArgumentsLength);

internal static partial class ScriptPacketWire
{
    internal static ScriptDispatchMethodEntry ReadDispatchMethodEntry(ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchMethodEntrySize, nameof(source));
        var entry = new ScriptDispatchMethodEntry(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[32..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[40..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[44..]));
        ValidateMethodEntry(entry);
        return entry;
    }

    internal static void WriteDispatchMethodEntry(Span<byte> destination, ScriptDispatchMethodEntry entry)
    {
        RequireDestination(destination, DispatchMethodEntrySize, nameof(destination));
        ValidateMethodEntry(entry);
        BinaryPrimitives.WriteUInt64LittleEndian(destination, entry.GcHandle);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], entry.EntityBits);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], entry.TypeId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[24..], entry.AttachmentIdentity);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[32..], entry.MethodId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[40..], entry.ArgumentsOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[44..], entry.ArgumentsLength);
    }

    private static void ValidateMethodEntry(ScriptDispatchMethodEntry entry)
    {
        if (entry.GcHandle == 0 || entry.EntityBits == 0 || entry.TypeId == 0 ||
            entry.AttachmentIdentity == 0 || entry.MethodId == 0)
            throw new InvalidDataException("Method dispatch has an incomplete target identity.");
        if ((entry.ArgumentsLength == 0) != (entry.ArgumentsOffset == 0) ||
            (entry.ArgumentsOffset & 7) != 0)
            throw new InvalidDataException("Method dispatch argument range is not canonical.");
    }
}
