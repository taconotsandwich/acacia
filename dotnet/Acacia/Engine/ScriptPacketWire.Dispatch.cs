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
        BinaryPrimitives.WriteUInt32LittleEndian(destination[28..], entry.FixedBlob.Length);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[32..], entry.FixedBlob.Address);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[40..], entry.FixedBlob.Generation);
    }

    internal static ScriptDispatchPhaseEntry ReadDispatchPhaseEntry(ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchPhaseEntrySize, nameof(source));
        return new ScriptDispatchPhaseEntry(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            (ScriptDispatchEntryFlags)BinaryPrimitives.ReadUInt32LittleEndian(source[24..]),
            new ScriptFixedBlob(
                BinaryPrimitives.ReadUInt64LittleEndian(source[32..]),
                BinaryPrimitives.ReadUInt32LittleEndian(source[28..]),
                BinaryPrimitives.ReadUInt64LittleEndian(source[40..])));
    }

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
        if (kindValue > (ushort)ScriptDispatchControlKind.InputProviders ||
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
    }

    internal static ScriptDispatchAttachmentEntry ReadDispatchAttachmentEntry(
        ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchAttachmentEntrySize, nameof(source));
        var entry = new ScriptDispatchAttachmentEntry(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            source[32]);
        for (int offset = 33; offset < DispatchAttachmentEntrySize; offset++)
        {
            if (source[offset] != 0)
                throw new InvalidDataException(
                    "Dispatch attachment entry reserved padding is nonzero.");
        }
        ValidateAttachmentEntry(entry);
        return entry;
    }

    internal static void WriteDispatchCollisionEntry(
        Span<byte> destination,
        ScriptDispatchCollisionEntry entry)
    {
        RequireDestination(destination, DispatchCollisionEntrySize, nameof(destination));
        ValidateCollisionEntry(entry);
        destination[..DispatchCollisionEntrySize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, entry.GcHandle);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], entry.EntityBits);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], entry.OtherEntityBits);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[24..], entry.ContactsOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[28..], entry.ContactsCount);
        BinaryPrimitives.WriteSingleLittleEndian(destination[32..], entry.Impulse0);
        BinaryPrimitives.WriteSingleLittleEndian(destination[36..], entry.Impulse1);
        destination[40] = entry.Kind;
    }

    internal static ScriptDispatchCollisionEntry ReadDispatchCollisionEntry(
        ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchCollisionEntrySize, nameof(source));
        if (source[41..DispatchCollisionEntrySize].IndexOfAnyExcept((byte)0) >= 0)
            throw new InvalidDataException("Dispatch collision entry reserved bytes are nonzero.");
        var entry = new ScriptDispatchCollisionEntry(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[28..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[32..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[36..]),
            source[40]);
        ValidateCollisionEntry(entry);
        return entry;
    }

    internal static void WriteDispatchTriggerEntry(
        Span<byte> destination,
        ScriptDispatchTriggerEntry entry)
    {
        RequireDestination(destination, DispatchTriggerEntrySize, nameof(destination));
        ValidateTriggerEntry(entry);
        destination[..DispatchTriggerEntrySize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, entry.GcHandle);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], entry.EntityBits);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], entry.OtherEntityBits);
        destination[24] = entry.Kind;
    }

    internal static ScriptDispatchTriggerEntry ReadDispatchTriggerEntry(
        ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchTriggerEntrySize, nameof(source));
        if (source[25..DispatchTriggerEntrySize].IndexOfAnyExcept((byte)0) >= 0)
            throw new InvalidDataException("Dispatch trigger entry reserved bytes are nonzero.");
        var entry = new ScriptDispatchTriggerEntry(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            source[24]);
        ValidateTriggerEntry(entry);
        return entry;
    }

    internal static void WriteDispatchContactPoint3D(
        Span<byte> destination,
        ScriptDispatchContactPoint3D contact)
    {
        RequireDestination(destination, DispatchContactPoint3DSize, nameof(destination));
        ValidateContactPoint3D(contact);
        BinaryPrimitives.WriteSingleLittleEndian(destination, contact.PositionX);
        BinaryPrimitives.WriteSingleLittleEndian(destination[4..], contact.PositionY);
        BinaryPrimitives.WriteSingleLittleEndian(destination[8..], contact.PositionZ);
        BinaryPrimitives.WriteSingleLittleEndian(destination[12..], contact.NormalX);
        BinaryPrimitives.WriteSingleLittleEndian(destination[16..], contact.NormalY);
        BinaryPrimitives.WriteSingleLittleEndian(destination[20..], contact.NormalZ);
        BinaryPrimitives.WriteSingleLittleEndian(destination[24..], contact.Penetration);
        BinaryPrimitives.WriteSingleLittleEndian(destination[28..], contact.Impulse);
    }

    internal static ScriptDispatchContactPoint3D ReadDispatchContactPoint3D(
        ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchContactPoint3DSize, nameof(source));
        var contact = new ScriptDispatchContactPoint3D(
            BinaryPrimitives.ReadSingleLittleEndian(source),
            BinaryPrimitives.ReadSingleLittleEndian(source[4..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[8..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[12..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[16..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[20..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[24..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[28..]));
        ValidateContactPoint3D(contact);
        return contact;
    }

    internal static void WriteDispatchContactPoint2D(
        Span<byte> destination,
        ScriptDispatchContactPoint2D contact)
    {
        RequireDestination(destination, DispatchContactPoint2DSize, nameof(destination));
        ValidateContactPoint2D(contact);
        BinaryPrimitives.WriteSingleLittleEndian(destination, contact.PositionX);
        BinaryPrimitives.WriteSingleLittleEndian(destination[4..], contact.PositionY);
        BinaryPrimitives.WriteSingleLittleEndian(destination[8..], contact.NormalX);
        BinaryPrimitives.WriteSingleLittleEndian(destination[12..], contact.NormalY);
        BinaryPrimitives.WriteSingleLittleEndian(destination[16..], contact.Penetration);
        BinaryPrimitives.WriteSingleLittleEndian(destination[20..], contact.Impulse);
    }

    internal static ScriptDispatchContactPoint2D ReadDispatchContactPoint2D(
        ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchContactPoint2DSize, nameof(source));
        var contact = new ScriptDispatchContactPoint2D(
            BinaryPrimitives.ReadSingleLittleEndian(source),
            BinaryPrimitives.ReadSingleLittleEndian(source[4..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[8..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[12..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[16..]),
            BinaryPrimitives.ReadSingleLittleEndian(source[20..]));
        ValidateContactPoint2D(contact);
        return contact;
    }

}
