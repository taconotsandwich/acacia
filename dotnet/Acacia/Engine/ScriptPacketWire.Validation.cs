
namespace Acacia.Engine;

internal static partial class ScriptPacketWire
{
    internal static ReadOnlySpan<byte> Slice(
        ReadOnlySpan<byte> packet,
        uint offset,
        uint length,
        int alignment,
        string label)
    {
        if (length == 0)
        {
            if (offset != 0)
                throw new InvalidDataException($"{label} uses a nonzero offset for an empty range.");
            return ReadOnlySpan<byte>.Empty;
        }
        if (offset == 0 || alignment > 1 && offset % (uint)alignment != 0)
            throw new InvalidDataException($"{label} offset is missing or misaligned.");
        ulong end = (ulong)offset + length;
        if (end > (ulong)packet.Length)
            throw new InvalidDataException($"{label} range exceeds the script packet.");
        return packet.Slice(checked((int)offset), checked((int)length));
    }

    internal static ReadOnlySpan<byte> SliceRecords(
        ReadOnlySpan<byte> packet,
        uint offset,
        uint count,
        int recordSize,
        string label)
    {
        if (count == 0)
        {
            if (offset != 0)
                throw new InvalidDataException($"{label} uses a nonzero offset for an empty record set.");
            return ReadOnlySpan<byte>.Empty;
        }
        ulong length = (ulong)count * checked((uint)recordSize);
        if (length > int.MaxValue)
            throw new InvalidDataException($"{label} record set is too large.");
        return Slice(packet, offset, checked((uint)length), 8, label);
    }

    internal static void RequireZeroPadding(
        ReadOnlySpan<byte> packet,
        int start,
        int end,
        string label)
    {
        if (start < 0 || end < start || end > packet.Length)
            throw new InvalidDataException($"{label} padding range is invalid.");
        if (packet[start..end].IndexOfAnyExcept((byte)0) >= 0)
            throw new InvalidDataException($"{label} padding is nonzero.");
    }

    private static void ValidateHeaderRanges(int capacity, ScriptPacketHeader header)
    {
        if (capacity > MaxPacketBytes)
            throw new InvalidDataException("Script packet capacity exceeds the ABI limit.");
        if (header.UsedBytes < HeaderSize || header.UsedBytes > capacity ||
            header.UsedBytes > MaxPacketBytes)
        {
            throw new InvalidDataException("Script packet used-byte count is outside the supplied buffer.");
        }
        if (header.RequiredBytes > MaxPacketBytes)
            throw new InvalidDataException("Script packet required-byte count exceeds the ABI limit.");
        if (header.Status == ScriptPacketStatus.BufferTooSmall)
        {
            if (header.UsedBytes != HeaderSize || header.RequiredBytes <= capacity ||
                header.RecordCount != 0 || header.RecordsOffset != 0 ||
                header.PayloadOffset != 0 || header.PayloadLength != 0)
            {
                throw new InvalidDataException("BUFFER_TOO_SMALL response is not canonical.");
            }
            return;
        }
        bool response = (header.Flags & ScriptPacketFlags.Response) != 0;
        if (response && header.RequiredBytes != header.UsedBytes ||
            !response && header.RequiredBytes != 0)
            throw new InvalidDataException("Script packet required-byte count is not canonical.");
        ValidateOffsetCountPair(header.RecordCount, header.RecordsOffset, "top-level records");
        ValidateOffsetCountPair(header.PayloadLength, header.PayloadOffset, "payload");
        if (header.RecordsOffset != 0 && header.RecordsOffset % 8 != 0 ||
            header.PayloadOffset != 0 && header.PayloadOffset % 8 != 0)
        {
            throw new InvalidDataException("Script packet top-level ranges are not 8-byte aligned.");
        }
        if (header.RecordsOffset >= header.UsedBytes && header.RecordCount != 0)
            throw new InvalidDataException("Script packet record range starts outside used bytes.");
        ulong payloadEnd = (ulong)header.PayloadOffset + header.PayloadLength;
        if (payloadEnd > header.UsedBytes)
            throw new InvalidDataException("Script packet payload range exceeds used bytes.");
        if (response && header.Status != ScriptPacketStatus.Ok)
        {
            if (header.RecordCount != 0 || header.RecordsOffset != 0)
                throw new InvalidDataException("Failed script packet response contains records.");
            if (header.PayloadLength == 0)
                throw new InvalidDataException("Failed script packet response is missing error detail.");
            if (header.PayloadLength > MaxUtf8Bytes ||
                header.PayloadOffset != HeaderSize ||
                header.UsedBytes != HeaderSize + header.PayloadLength)
            {
                throw new InvalidDataException("Error response detail does not canonically follow the header.");
            }
        }
    }

    private static void ValidateFlagState(ScriptPacketHeader header)
    {
        bool response = (header.Flags & ScriptPacketFlags.Response) != 0;
        ScriptPacketFlags stateFlags = header.Flags & ~ScriptPacketFlags.Response;
        if (!response)
        {
            bool dispatch = header.Opcode is ScriptPacketOpcode.DispatchPhase or
                ScriptPacketOpcode.DispatchControl;
            bool storageEpochValid = dispatch
                ? header.StorageEpoch != 0 && header.TransactionId == 0
                : header.StorageEpoch == 0;
            if (stateFlags != ScriptPacketFlags.None || header.Status != ScriptPacketStatus.Ok ||
                !storageEpochValid)
            {
                throw new InvalidDataException("Script packet request carries response-only state.");
            }
            return;
        }

        bool unchanged = (header.Flags & ScriptPacketFlags.Unchanged) != 0;
        bool reset = (header.Flags & ScriptPacketFlags.ResetCaches) != 0;
        bool fatal = (header.Flags & ScriptPacketFlags.Fatal) != 0;
        if (unchanged)
        {
            if (header.Opcode != ScriptPacketOpcode.Fetch ||
                header.Status != ScriptPacketStatus.Ok || reset || fatal ||
                header.RecordCount != 0 || header.RecordsOffset != 0 ||
                header.PayloadOffset != 0 || header.PayloadLength != 0 ||
                header.UsedBytes != HeaderSize)
            {
                throw new InvalidDataException("Script packet UNCHANGED response is not canonical.");
            }
        }
        if (reset && (header.Status != ScriptPacketStatus.Ok || unchanged || fatal))
            throw new InvalidDataException("Script packet RESET_CACHES response is not canonical.");
        bool fatalStatus = header.Status is ScriptPacketStatus.RevisionConflict or
            ScriptPacketStatus.FatalManaged or ScriptPacketStatus.AccessViolation or
            ScriptPacketStatus.Internal;
        if (fatal)
        {
            if (!fatalStatus || unchanged || reset || header.RecordCount != 0 ||
                header.RecordsOffset != 0 || header.PayloadLength == 0 ||
                header.PayloadLength > MaxUtf8Bytes)
            {
                throw new InvalidDataException("Script packet FATAL response is not canonical.");
            }
        }
        else if (fatalStatus)
        {
            throw new InvalidDataException("Fatal script packet response is missing the FATAL flag.");
        }
        if (header.Status != ScriptPacketStatus.Ok &&
            (header.RecordCount != 0 || header.RecordsOffset != 0))
        {
            throw new InvalidDataException("Failed script packet response contains records.");
        }
    }

    private static void ValidateDelta(float deltaSeconds)
    {
        if (!float.IsFinite(deltaSeconds) || deltaSeconds < 0)
            throw new InvalidDataException("Dispatch delta seconds must be finite and nonnegative.");
    }

    private static void ValidateDispatchEntry(
        ScriptDispatchPhaseEntry entry,
        ScriptDispatchPhase phase,
        bool validatePhase)
    {
        const ScriptDispatchEntryFlags known =
            ScriptDispatchEntryFlags.Start | ScriptDispatchEntryFlags.Invoke;
        if (entry.GcHandle == 0 || entry.EntityBits == 0 || entry.TypeId == 0 ||
            entry.Flags == ScriptDispatchEntryFlags.None || (entry.Flags & ~known) != 0 ||
            validatePhase && phase != ScriptDispatchPhase.Update &&
            (entry.Flags & ScriptDispatchEntryFlags.Start) != 0)
        {
            throw new InvalidDataException("Dispatch phase entry is not canonical.");
        }
        ScriptFixedBlob blob = entry.FixedBlob;
        if (blob.Generation == 0 ? blob.Address != 0 || blob.Length != 0 : blob.Address == 0)
            throw new InvalidDataException("Dispatch phase entry fixed blob is not canonical.");
    }

    private static void ValidateDispatchControl(ScriptDispatchControlRecord record)
    {
        if (record.DispatchSerial == 0)
            throw new InvalidDataException("Dispatch control uses reserved serial zero.");
        if (record.EntryCount > MaxPhaseEntries)
            throw new InvalidDataException("Dispatch control entry count exceeds the ABI limit.");
        bool emptyKind = record.Kind is ScriptDispatchControlKind.BeginFrame or
            ScriptDispatchControlKind.EndFrame or ScriptDispatchControlKind.PumpEvents or
            ScriptDispatchControlKind.InputFixedStep or ScriptDispatchControlKind.InputProviders;
        bool entityDestroyedKind = record.Kind == ScriptDispatchControlKind.EntityDestroyed;
        bool lifecycleKind = record.Kind is ScriptDispatchControlKind.InvokeMethod or
            ScriptDispatchControlKind.BindAttachment or
            ScriptDispatchControlKind.Awake or
            ScriptDispatchControlKind.Enable or ScriptDispatchControlKind.Disable or
            ScriptDispatchControlKind.Destroy or
            ScriptDispatchControlKind.ApplicationQuit or
            ScriptDispatchControlKind.ApplicationFocusGained or
            ScriptDispatchControlKind.ApplicationFocusLost;
        bool physicsKind = record.Kind is ScriptDispatchControlKind.Collision3D or
            ScriptDispatchControlKind.Trigger3D or ScriptDispatchControlKind.Collision2D or
            ScriptDispatchControlKind.Trigger2D;
        if (emptyKind)
        {
            if (record.EntriesOffset != 0 || record.EntryCount != 0 ||
                record.ContextEntityBits != 0)
                throw new InvalidDataException("Empty dispatch control carries entries or context.");
            return;
        }
        if (entityDestroyedKind)
        {
            if (record.EntriesOffset != 0 || record.EntryCount != 0 ||
                record.ContextEntityBits == 0)
                throw new InvalidDataException("Entity-destroyed dispatch control is not canonical.");
            return;
        }
        if (lifecycleKind)
        {
            if (record.EntriesOffset == 0 || record.EntryCount == 0 ||
                record.ContextEntityBits != 0)
                throw new InvalidDataException("Lifecycle dispatch control is not canonical.");
            return;
        }
        if (record.Kind == ScriptDispatchControlKind.RetireReferences)
        {
            if (record.EntriesOffset == 0 || record.EntryCount == 0 ||
                record.ContextEntityBits == 0)
                throw new InvalidDataException("Retirement dispatch control is not canonical.");
            return;
        }
        if (physicsKind)
        {
            if (record.EntriesOffset == 0 || record.EntryCount == 0 ||
                record.ContextEntityBits != 0)
                throw new InvalidDataException("Physics dispatch control is not canonical.");
            return;
        }
        throw new InvalidDataException("Dispatch control kind is not defined.");
    }

    private static void ValidateLifecycleEntry(ScriptDispatchLifecycleEntry entry)
    {
        if (entry.GcHandle == 0 || entry.EntityBits == 0 || entry.TypeId == 0)
            throw new InvalidDataException("Dispatch lifecycle entry contains a reserved zero identity.");
    }

    private static void ValidateAttachmentEntry(ScriptDispatchAttachmentEntry entry)
    {
        if (entry.GcHandle == 0 || entry.EntityBits == 0 || entry.TypeId == 0 ||
            entry.AttachmentIdentity == 0 || entry.Enabled > 1)
        {
            throw new InvalidDataException("Dispatch attachment entry contains a reserved zero identity.");
        }
    }

    private static void ValidateCollisionEntry(ScriptDispatchCollisionEntry entry)
    {
        if (entry.GcHandle == 0 || entry.EntityBits == 0 || entry.OtherEntityBits == 0 ||
            entry.Kind > 2 || !float.IsFinite(entry.Impulse0) ||
            !float.IsFinite(entry.Impulse1) || entry.ContactsCount > MaxCollectionElements)
        {
            throw new InvalidDataException("Dispatch collision entry is not canonical.");
        }
        ValidateOptionalRange(entry.ContactsOffset, entry.ContactsCount, "dispatch collision contacts");
    }

    private static void ValidateTriggerEntry(ScriptDispatchTriggerEntry entry)
    {
        if (entry.GcHandle == 0 || entry.EntityBits == 0 || entry.OtherEntityBits == 0 ||
            entry.Kind > 2)
        {
            throw new InvalidDataException("Dispatch trigger entry is not canonical.");
        }
    }

    private static void ValidateContactPoint3D(ScriptDispatchContactPoint3D contact)
    {
        if (!float.IsFinite(contact.PositionX) || !float.IsFinite(contact.PositionY) ||
            !float.IsFinite(contact.PositionZ) || !float.IsFinite(contact.NormalX) ||
            !float.IsFinite(contact.NormalY) || !float.IsFinite(contact.NormalZ) ||
            !float.IsFinite(contact.Penetration) || !float.IsFinite(contact.Impulse))
        {
            throw new InvalidDataException("Dispatch 3D contact point contains a non-finite value.");
        }
    }

    private static void ValidateContactPoint2D(ScriptDispatchContactPoint2D contact)
    {
        if (!float.IsFinite(contact.PositionX) || !float.IsFinite(contact.PositionY) ||
            !float.IsFinite(contact.NormalX) || !float.IsFinite(contact.NormalY) ||
            !float.IsFinite(contact.Penetration) || !float.IsFinite(contact.Impulse))
        {
            throw new InvalidDataException("Dispatch 2D contact point contains a non-finite value.");
        }
    }

    private static void ValidateOptionalRange(uint offset, uint count, string label)
    {
        if ((offset == 0) != (count == 0) || offset != 0 && offset % 8 != 0)
            throw new InvalidDataException($"{label} offset/count pair is not canonical.");
    }

    private static void ValidateOffsetCountPair(uint countOrLength, uint offset, string label)
    {
        if ((countOrLength == 0) != (offset == 0))
            throw new InvalidDataException($"Script packet {label} offset/count pair is not canonical.");
    }

    private static void RequireDestination(Span<byte> destination, int size, string parameterName)
    {
        if (destination.Length < size)
            throw new ArgumentException($"Destination requires at least {size} bytes.", parameterName);
    }

    private static void RequireSource(ReadOnlySpan<byte> source, int size, string parameterName)
    {
        if (source.Length < size)
            throw new InvalidDataException($"{parameterName} requires at least {size} bytes.");
    }
}
