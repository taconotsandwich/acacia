using System.Buffers.Binary;

namespace Acacia.Engine;

internal static partial class ScriptPacketWire
{
    internal static void WriteDispatchPhase(
        Span<byte> destination,
        ScriptDispatchPhaseRecord record)
    {
        RequireDestination(destination, DispatchPhaseSize, nameof(destination));
        ValidateDelta(record.DeltaSeconds);
        destination[..DispatchPhaseSize].Clear();
        BinaryPrimitives.WriteUInt16LittleEndian(destination, (ushort)record.Phase);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[8..], record.EntriesOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[12..], record.EntryCount);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], record.DispatchSerial);
        BinaryPrimitives.WriteSingleLittleEndian(destination[24..], record.DeltaSeconds);
    }

    internal static ScriptDispatchPhaseRecord ReadDispatchPhase(ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchPhaseSize, nameof(source));
        ushort phaseValue = BinaryPrimitives.ReadUInt16LittleEndian(source);
        if (phaseValue > (ushort)ScriptDispatchPhase.LateUpdate ||
            BinaryPrimitives.ReadUInt16LittleEndian(source[2..]) != 0 ||
            BinaryPrimitives.ReadUInt32LittleEndian(source[4..]) != 0 ||
            BinaryPrimitives.ReadUInt32LittleEndian(source[28..]) != 0)
        {
            throw new InvalidDataException("Dispatch phase record is not canonical.");
        }
        float deltaSeconds = BinaryPrimitives.ReadSingleLittleEndian(source[24..]);
        ValidateDelta(deltaSeconds);
        ulong serial = BinaryPrimitives.ReadUInt64LittleEndian(source[16..]);
        if (serial == 0)
            throw new InvalidDataException("Dispatch phase uses reserved serial zero.");
        var record = new ScriptDispatchPhaseRecord(
            (ScriptDispatchPhase)phaseValue,
            BinaryPrimitives.ReadUInt32LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[12..]),
            serial,
            deltaSeconds);
        ValidateOptionalRange(record.EntriesOffset, record.EntryCount, "dispatch phase entries");
        if (record.EntryCount > MaxPhaseEntries)
            throw new InvalidDataException("Dispatch phase entry count exceeds the ABI limit.");
        return record;
    }

    internal static void WriteDispatchPhaseEntry(
        Span<byte> destination,
        ScriptDispatchPhaseEntry entry)
    {
        RequireDestination(destination, DispatchPhaseEntrySize, nameof(destination));
        ValidateDispatchEntry(entry, ScriptDispatchPhase.Update, validatePhase: false);
        destination[..DispatchPhaseEntrySize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, entry.GcHandle);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], entry.EntityBits);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], entry.TypeId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[24..], (uint)entry.Flags);
        WriteFixedBlob(destination[28..], entry.FixedBlob);
    }

    internal static ScriptDispatchPhaseEntry ReadDispatchPhaseEntry(ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchPhaseEntrySize, nameof(source));
        return new ScriptDispatchPhaseEntry(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            (ScriptDispatchEntryFlags)BinaryPrimitives.ReadUInt32LittleEndian(source[24..]),
            ReadFixedBlob(source[28..]));
    }

    private static void WriteFixedBlob(Span<byte> destination, ScriptFixedBlob blob)
    {
        BinaryPrimitives.WriteUInt32LittleEndian(destination, blob.Length);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[4..], blob.Page);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[6..], blob.WordOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[8..], blob.Generation);
    }

    private static ScriptFixedBlob ReadFixedBlob(ReadOnlySpan<byte> source) => new(
        BinaryPrimitives.ReadUInt16LittleEndian(source[4..]),
        BinaryPrimitives.ReadUInt16LittleEndian(source[6..]),
        BinaryPrimitives.ReadUInt32LittleEndian(source),
        BinaryPrimitives.ReadUInt32LittleEndian(source[8..]));

    internal static void ReadDispatchPhaseEntries(
        ReadOnlySpan<byte> packet,
        ScriptDispatchPhaseRecord phase,
        Span<ScriptDispatchPhaseEntry> entries)
    {
        if (entries.Length != phase.EntryCount)
            throw new ArgumentException("Destination does not match the phase entry count.", nameof(entries));
        ReadOnlySpan<byte> records = SliceRecords(
            packet,
            phase.EntriesOffset,
            phase.EntryCount,
            DispatchPhaseEntrySize,
            "dispatch phase entries");
        for (int index = 0; index < entries.Length; index++)
        {
            ScriptDispatchPhaseEntry entry = ReadDispatchPhaseEntry(
                records.Slice(index * DispatchPhaseEntrySize));
            ValidateDispatchEntry(entry, phase.Phase, validatePhase: true);
            entries[index] = entry;
        }
    }

    internal static void WriteDispatchControl(
        Span<byte> destination,
        ScriptDispatchControlRecord record)
    {
        RequireDestination(destination, DispatchControlSize, nameof(destination));
        ValidateDispatchControl(record);
        destination[..DispatchControlSize].Clear();
        BinaryPrimitives.WriteUInt16LittleEndian(destination, (ushort)record.Kind);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[8..], record.EntriesOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[12..], record.EntryCount);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], record.DispatchSerial);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[24..], record.ContextEntityBits);
    }

    internal static ScriptDispatchControlRecord ReadDispatchControl(ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchControlSize, nameof(source));
        ushort kindValue = BinaryPrimitives.ReadUInt16LittleEndian(source);
        if (kindValue > (ushort)ScriptDispatchControlKind.DispatchUiEvent ||
            BinaryPrimitives.ReadUInt16LittleEndian(source[2..]) != 0 ||
            BinaryPrimitives.ReadUInt32LittleEndian(source[4..]) != 0)
        {
            throw new InvalidDataException("Dispatch control record is not canonical.");
        }
        var record = new ScriptDispatchControlRecord(
            (ScriptDispatchControlKind)kindValue,
            BinaryPrimitives.ReadUInt32LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[12..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]));
        ValidateDispatchControl(record);
        return record;
    }

    internal static void WriteDispatchLifecycleEntry(
        Span<byte> destination,
        ScriptDispatchLifecycleEntry entry)
    {
        RequireDestination(destination, DispatchLifecycleEntrySize, nameof(destination));
        ValidateLifecycleEntry(entry);
        destination[..DispatchLifecycleEntrySize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, entry.GcHandle);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], entry.EntityBits);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], entry.TypeId);
    }

    internal static ScriptDispatchLifecycleEntry ReadDispatchLifecycleEntry(
        ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchLifecycleEntrySize, nameof(source));
        var entry = new ScriptDispatchLifecycleEntry(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]));
        ValidateLifecycleEntry(entry);
        return entry;
    }

    internal static void WriteDispatchAttachmentEntry(
        Span<byte> destination,
        ScriptDispatchAttachmentEntry entry)
    {
        RequireDestination(destination, DispatchAttachmentEntrySize, nameof(destination));
        ValidateAttachmentEntry(entry);
        destination[..DispatchAttachmentEntrySize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, entry.GcHandle);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], entry.EntityBits);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], entry.TypeId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[24..], entry.AttachmentIdentity);
        destination[32] = entry.Enabled;
        WriteFixedBlob(destination[36..], entry.FixedBlob);
    }

    internal static ScriptDispatchAttachmentEntry ReadDispatchAttachmentEntry(
        ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchAttachmentEntrySize, nameof(source));
        for (int offset = 33; offset < 36; offset++)
        {
            if (source[offset] != 0)
                throw new InvalidDataException(
                    "Dispatch attachment entry reserved padding is nonzero.");
        }
        var entry = new ScriptDispatchAttachmentEntry(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            source[32],
            ReadFixedBlob(source[36..]));
        ValidateAttachmentEntry(entry);
        return entry;
    }
}
