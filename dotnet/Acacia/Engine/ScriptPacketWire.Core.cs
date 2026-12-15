using System.Buffers.Binary;

namespace Acacia.Engine;

internal static partial class ScriptPacketWire
{
    internal const uint Magic = 0x50534341;
    internal const ushort AbiVersion = 0;
    internal const ushort HeaderSize = 64;
    internal const int OwnerKeySize = 48;
    internal const int FetchQuerySize = 64;
    internal const int OwnerSnapshotSize = 104;
    internal const int DynamicFieldSize = 24;
    internal const int ResolvedReferenceSize = 64;
    internal const int PatchOwnerSize = 64;
    internal const int MutationPatchSize = 32;
    internal const int OwnerRevisionSize = 80;
    internal const int PatchResultSize = 16;
    internal const int InstallHandleRequestSize = 64;
    internal const int InstallHandleResultSize = 24;
    internal const int PrepareSize = 96;
    internal const int AdoptNodeSize = 40;
    internal const int AdoptFieldSize = 24;
    internal const int PrepareReceiptSize = 48;
    internal const int PreparedPlanSize = 32;
    internal const int AdoptionIdentitySize = 40;
    internal const int RetirementIdentitySize = 48;
    internal const int CommitBodySize = 48;
    internal const int CommitHandleSize = 48;
    internal const int CommitReceiptSize = 48;
    internal const int DispatchPhaseSize = 32;
    internal const int DispatchPhaseEntrySize = 40;
    internal const int DispatchControlSize = 32;
    internal const int DispatchLifecycleEntrySize = 24;
    internal const int DispatchAttachmentEntrySize = 48;
    internal const int DispatchMethodEntrySize = 48;

    internal const int MaxPacketBytes = 16_777_216;
    internal const int MaxFixedBlobBytes = 65_552;
    internal const int FixedArenaPageBytes = 131_072;
    internal const int FixedArenaMaxPages = 4_096;
    internal const int FixedArenaWordBytes = 8;
    internal const int FixedArenaSlotHeaderBytes = 8;
    internal const int MaxDynamicFieldBytes = 8_388_608;
    internal const int MaxOwnerBytes = 12_582_912;
    internal const int MaxUtf8Bytes = 4_096;
    internal const int MaxQueriesOrPatches = 4_096;
    internal const int MaxAdoptedNodes = 16_384;
    internal const int MaxPhaseEntries = 65_535;
    internal const int MaxCollectionElements = 1_048_576;
    internal const int MaxParseNesting = 64;

    private const ScriptPacketFlags KnownPacketFlags =
        ScriptPacketFlags.Response
        | ScriptPacketFlags.ResetCaches
        | ScriptPacketFlags.Unchanged
        | ScriptPacketFlags.Fatal;

    internal static int Align8(int value)
    {
        if (value < 0 || value > MaxPacketBytes)
            throw new ArgumentOutOfRangeException(nameof(value));
        return checked((value + 7) & ~7);
    }

    internal static void WriteHeader(Span<byte> destination, ScriptPacketHeader header)
    {
        RequireDestination(destination, HeaderSize, nameof(destination));
        destination[..HeaderSize].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, Magic);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[4..], AbiVersion);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[6..], HeaderSize);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[8..], (ushort)header.Opcode);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[10..], (ushort)header.Flags);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[12..], (uint)header.Status);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[16..], header.UsedBytes);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[20..], header.RequiredBytes);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[24..], header.RecordCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[28..], header.RecordsOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[32..], header.PayloadOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[36..], header.PayloadLength);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[40..], header.RequestId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[48..], header.TransactionId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[56..], header.StorageEpoch);
    }

    internal static ScriptPacketHeader ReadHeader(ReadOnlySpan<byte> packet)
    {
        if (packet.Length < HeaderSize)
            throw new InvalidDataException("Script packet is shorter than its 64-byte header.");
        if (BinaryPrimitives.ReadUInt32LittleEndian(packet) != Magic)
            throw new InvalidDataException("Script packet magic does not match ACSP.");
        ushort abi = BinaryPrimitives.ReadUInt16LittleEndian(packet[4..]);
        if (abi != AbiVersion)
            throw new InvalidDataException($"Script packet ABI: unsupported version {abi}; expected {AbiVersion}.");
        if (BinaryPrimitives.ReadUInt16LittleEndian(packet[6..]) != HeaderSize)
            throw new InvalidDataException("Script packet header size is not canonical.");

        ushort opcodeValue = BinaryPrimitives.ReadUInt16LittleEndian(packet[8..]);
        if (!EnumGuards.IsDefined((ScriptPacketOpcode)opcodeValue))
            throw new InvalidDataException($"Script packet opcode 0x{opcodeValue:X4} is not defined.");
        var flags = (ScriptPacketFlags)BinaryPrimitives.ReadUInt16LittleEndian(packet[10..]);
        if ((flags & ~KnownPacketFlags) != 0)
            throw new InvalidDataException("Script packet carries unknown header flags.");
        uint statusValue = BinaryPrimitives.ReadUInt32LittleEndian(packet[12..]);
        if (statusValue > (uint)ScriptPacketStatus.FatalManaged)
            throw new InvalidDataException($"Script packet status {statusValue} is not defined.");

        var header = new ScriptPacketHeader(
            (ScriptPacketOpcode)opcodeValue,
            flags,
            (ScriptPacketStatus)statusValue,
            BinaryPrimitives.ReadUInt32LittleEndian(packet[16..]),
            BinaryPrimitives.ReadUInt32LittleEndian(packet[20..]),
            BinaryPrimitives.ReadUInt32LittleEndian(packet[24..]),
            BinaryPrimitives.ReadUInt32LittleEndian(packet[28..]),
            BinaryPrimitives.ReadUInt32LittleEndian(packet[32..]),
            BinaryPrimitives.ReadUInt32LittleEndian(packet[36..]),
            BinaryPrimitives.ReadUInt64LittleEndian(packet[40..]),
            BinaryPrimitives.ReadUInt64LittleEndian(packet[48..]),
            BinaryPrimitives.ReadUInt64LittleEndian(packet[56..])
        );
        ValidateFlagState(header);
        ValidateHeaderRanges(packet.Length, header);
        return header;
    }

    internal static void WriteOwnerKey(Span<byte> destination, ScriptOwnerKey owner)
    {
        RequireDestination(destination, OwnerKeySize, nameof(destination));
        owner.Validate();
        destination[..OwnerKeySize].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, (uint)owner.Kind);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], owner.EntityBits);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], owner.TypeId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[24..], owner.LayoutId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[32..], owner.TableOwnerId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[40..], owner.ReferenceId);
    }

    internal static ScriptOwnerKey ReadOwnerKey(ReadOnlySpan<byte> source)
    {
        RequireSource(source, OwnerKeySize, nameof(source));
        if (BinaryPrimitives.ReadUInt32LittleEndian(source[4..]) != 0)
            throw new InvalidDataException("Script packet owner reserved bytes are nonzero.");
        uint kindValue = BinaryPrimitives.ReadUInt32LittleEndian(source);
        if (kindValue > (uint)ScriptOwnerKind.Reference)
            throw new InvalidDataException($"Script packet owner kind {kindValue} is not defined.");
        var owner = new ScriptOwnerKey(
            (ScriptOwnerKind)kindValue,
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[32..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[40..])
        );
        owner.Validate();
        return owner;
    }

    internal static void WriteFetchQuery(Span<byte> destination, ScriptFetchQuery record)
    {
        RequireDestination(destination, FetchQuerySize, nameof(destination));
        destination[..FetchQuerySize].Clear();
        WriteOwnerKey(destination, record.Owner);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[48..], record.KnownOwnerRevision);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[56..], record.FieldIdsOffset);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[60..], record.FieldCount);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[62..], (ushort)record.Flags);
    }

    internal static ScriptFetchQuery ReadFetchQuery(ReadOnlySpan<byte> source)
    {
        RequireSource(source, FetchQuerySize, nameof(source));
        var flags = (ScriptFetchFlags)BinaryPrimitives.ReadUInt16LittleEndian(source[62..]);
        if (
            (
                flags
                & ~(
                    ScriptFetchFlags.Fixed
                    | ScriptFetchFlags.AllDynamic
                    | ScriptFetchFlags.ResolveReferences
                    | ScriptFetchFlags.MetadataOnly
                )
            ) != 0
        )
        {
            throw new InvalidDataException("Script fetch query carries unknown flags.");
        }
        return new ScriptFetchQuery(
            ReadOwnerKey(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[48..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[56..]),
            BinaryPrimitives.ReadUInt16LittleEndian(source[60..]),
            flags
        );
    }

    internal static ScriptOwnerSnapshot ReadOwnerSnapshot(ReadOnlySpan<byte> source)
    {
        RequireSource(source, OwnerSnapshotSize, nameof(source));
        return new ScriptOwnerSnapshot(
            ReadOwnerKey(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[48..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[56..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[64..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[72..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[76..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[80..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[84..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[88..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[92..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[96..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[100..])
        );
    }

    internal static void WriteOwnerSnapshot(Span<byte> destination, ScriptOwnerSnapshot record)
    {
        RequireDestination(destination, OwnerSnapshotSize, nameof(destination));
        destination[..OwnerSnapshotSize].Clear();
        WriteOwnerKey(destination, record.Owner);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[48..], record.OwnerRevision);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[56..], record.FixedRevision);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[64..], record.GraphRevision);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[72..], record.FixedOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[76..], record.FixedLength);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[80..], record.DynamicOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[84..], record.DynamicCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[88..], record.ReferencesOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[92..], record.ReferenceCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[96..], record.CanonicalNameOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[100..], record.CanonicalNameLength);
    }

    internal static ScriptDynamicFieldRecord ReadDynamicField(ReadOnlySpan<byte> source)
    {
        RequireSource(source, DynamicFieldSize, nameof(source));
        uint fieldId = BinaryPrimitives.ReadUInt32LittleEndian(source);
        if (fieldId == 0)
            throw new InvalidDataException("Script dynamic field uses reserved field ID zero.");
        ushort encodingValue = BinaryPrimitives.ReadUInt16LittleEndian(source[4..]);
        if (encodingValue > (ushort)ScriptDynamicEncoding.Set)
            throw new InvalidDataException($"Script dynamic encoding {encodingValue} is not defined.");
        var flags = (ScriptDynamicFieldFlags)BinaryPrimitives.ReadUInt16LittleEndian(source[6..]);
        if ((flags & ~(ScriptDynamicFieldFlags.IsNull | ScriptDynamicFieldFlags.ContainsReferences)) != 0)
            throw new InvalidDataException("Script dynamic field carries unknown flags.");
        return new ScriptDynamicFieldRecord(
            fieldId,
            (ScriptDynamicEncoding)encodingValue,
            flags,
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[20..])
        );
    }

    internal static void WriteDynamicField(Span<byte> destination, ScriptDynamicFieldRecord record)
    {
        RequireDestination(destination, DynamicFieldSize, nameof(destination));
        if (record.FieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(record));
        destination[..DynamicFieldSize].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, record.FieldId);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[4..], (ushort)record.Encoding);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[6..], (ushort)record.Flags);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.FieldRevision);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[16..], record.DataOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[20..], record.DataLength);
    }

    internal static ScriptResolvedReferenceRecord ReadResolvedReference(ReadOnlySpan<byte> source)
    {
        RequireSource(source, ResolvedReferenceSize, nameof(source));
        uint fieldId = BinaryPrimitives.ReadUInt32LittleEndian(source[4..]);
        if (fieldId == 0)
            throw new InvalidDataException("Resolved script reference uses reserved field ID zero.");
        ushort roleValue = BinaryPrimitives.ReadUInt16LittleEndian(source[12..]);
        if (roleValue > (ushort)ScriptResolvedReferenceRole.DynamicValue)
            throw new InvalidDataException($"Resolved script reference role {roleValue} is not defined.");
        var flags = (ScriptResolvedReferenceFlags)BinaryPrimitives.ReadUInt16LittleEndian(source[14..]);
        if (
            (
                flags
                & ~(
                    ScriptResolvedReferenceFlags.Null
                    | ScriptResolvedReferenceFlags.HandlePresent
                    | ScriptResolvedReferenceFlags.NamePresent
                )
            ) != 0
        )
        {
            throw new InvalidDataException("Resolved script reference carries unknown flags.");
        }
        return new ScriptResolvedReferenceRecord(
            BinaryPrimitives.ReadUInt32LittleEndian(source),
            fieldId,
            BinaryPrimitives.ReadUInt32LittleEndian(source[8..]),
            (ScriptResolvedReferenceRole)roleValue,
            flags,
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[32..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[40..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[48..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[56..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[60..])
        );
    }

    internal static void WriteResolvedReference(Span<byte> destination, ScriptResolvedReferenceRecord record)
    {
        RequireDestination(destination, ResolvedReferenceSize, nameof(destination));
        if (record.FieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(record));
        destination[..ResolvedReferenceSize].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, record.OccurrenceId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[4..], record.FieldId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[8..], record.WireOffset);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[12..], (ushort)record.Role);
        BinaryPrimitives.WriteUInt16LittleEndian(destination[14..], (ushort)record.Flags);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], record.ReferenceId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[24..], record.TableOwnerId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[32..], record.TypeId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[40..], record.LayoutId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[48..], record.GcHandle);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[56..], record.CanonicalNameOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[60..], record.CanonicalNameLength);
    }
}
