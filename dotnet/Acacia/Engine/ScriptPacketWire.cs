using System.Buffers.Binary;

namespace Acacia.Engine;

internal enum ScriptPacketOpcode : ushort
{
    Fetch = 0x0001,
    PatchNonReference = 0x0002,
    InstallHandles = 0x0003,
    Prepare = 0x0010,
    FetchPrepared = 0x0011,
    Commit = 0x0012,
    Abort = 0x0013,
    DispatchPhase = 0x8001,
    DispatchControl = 0x8002,
}

internal enum ScriptPacketStatus : uint
{
    Ok = 0,
    InvalidPacket = 1,
    AbiMismatch = 2,
    BufferTooSmall = 3,
    LimitExceeded = 4,
    NotFound = 5,
    IdentityMismatch = 6,
    RevisionConflict = 7,
    TransactionNotFound = 8,
    TransactionState = 9,
    HandleRejected = 10,
    AccessViolation = 11,
    Internal = 12,
    FatalManaged = 13,
}

[Flags]
internal enum ScriptPacketFlags : ushort
{
    None = 0,
    Response = 1,
    ResetCaches = 2,
    Unchanged = 4,
    Fatal = 8,
}

[Flags]
internal enum ScriptFetchFlags : ushort
{
    None = 0,
    Fixed = 1,
    AllDynamic = 2,
    ResolveReferences = 4,
    MetadataOnly = 8,
}

internal enum ScriptOwnerKind : uint
{
    Script = 0,
    Reference = 1,
}

internal enum ScriptDynamicEncoding : ushort
{
    Opaque = 0,
    Scalar = 1,
    Array = 2,
    List = 3,
    Dictionary = 4,
    Set = 5,
}

[Flags]
internal enum ScriptDynamicFieldFlags : ushort
{
    None = 0,
    IsNull = 1,
    ContainsReferences = 2,
}

internal enum ScriptResolvedReferenceRole : ushort
{
    Fixed = 0,
    DynamicElement = 1,
    DynamicValue = 2,
}

[Flags]
internal enum ScriptResolvedReferenceFlags : ushort
{
    None = 0,
    Null = 1,
    HandlePresent = 2,
    NamePresent = 4,
}

[Flags]
internal enum ScriptMutationPatchFlags : uint
{
    None = 0,
    DetachedReferenceIds = 1,
}

[Flags]
internal enum ScriptInstallHandleResultFlags : uint
{
    None = 0,
    InstalledCandidate = 1,
    ExistingWinner = 2,
}

[Flags]
internal enum ScriptPrepareReceiptFlags : uint
{
    None = 0,
    CreatedTable = 1,
    NoTable = 2,
    HasRetirements = 4,
}

internal enum ScriptRetirementReason : uint
{
    Sweep = 0,
    Detach = 1,
    Despawn = 2,
    Reload = 3,
    PlayExit = 4,
}

internal enum ScriptDispatchPhase : ushort
{
    Update = 0,
    FixedUpdate = 1,
    LateUpdate = 2,
}

[Flags]
internal enum ScriptDispatchEntryFlags : uint
{
    None = 0,
    Start = 1,
    Invoke = 2,
}

internal enum ScriptDispatchControlKind : ushort
{
    BeginFrame = 0,
    EndFrame = 1,
    Awake = 2,
    Enable = 3,
    Disable = 4,
    Destroy = 5,
    RetireReferences = 6,
    PumpEvents = 7,
    Collision3D = 8,
    Trigger3D = 9,
    Collision2D = 10,
    Trigger2D = 11,
    EntityDestroyed = 12,
    BindAttachment = 13,
}

internal readonly record struct ScriptDispatchPhaseRecord(
    ScriptDispatchPhase Phase,
    uint EntriesOffset,
    uint EntryCount,
    ulong DispatchSerial,
    float DeltaSeconds);

internal readonly record struct ScriptDispatchPhaseEntry(
    ulong GcHandle,
    ulong EntityBits,
    ulong TypeId,
    ScriptDispatchEntryFlags Flags);

internal readonly record struct ScriptDispatchControlRecord(
    ScriptDispatchControlKind Kind,
    uint EntriesOffset,
    uint EntryCount,
    ulong DispatchSerial,
    ulong ContextEntityBits);

internal readonly record struct ScriptDispatchLifecycleEntry(
    ulong GcHandle,
    ulong EntityBits,
    ulong TypeId);

internal readonly record struct ScriptDispatchAttachmentEntry(
    ulong GcHandle,
    ulong EntityBits,
    ulong TypeId,
    ulong AttachmentIdentity,
    byte Enabled);

internal readonly record struct ScriptDispatchCollisionEntry(
    ulong GcHandle,
    ulong EntityBits,
    ulong OtherEntityBits,
    uint ContactsOffset,
    uint ContactsCount,
    float Impulse0,
    float Impulse1,
    byte Kind);

internal readonly record struct ScriptDispatchTriggerEntry(
    ulong GcHandle,
    ulong EntityBits,
    ulong OtherEntityBits,
    byte Kind);

internal readonly record struct ScriptDispatchContactPoint3D(
    float PositionX,
    float PositionY,
    float PositionZ,
    float NormalX,
    float NormalY,
    float NormalZ,
    float Penetration,
    float Impulse);

internal readonly record struct ScriptDispatchContactPoint2D(
    float PositionX,
    float PositionY,
    float NormalX,
    float NormalY,
    float Penetration,
    float Impulse);

internal readonly record struct ScriptOwnerKey(
    ScriptOwnerKind Kind,
    ulong EntityBits,
    ulong TypeId,
    ulong LayoutId,
    ulong TableOwnerId,
    ulong ReferenceId) : IComparable<ScriptOwnerKey>
{
    internal static ScriptOwnerKey ForScript(
        ulong entityBits,
        ulong scriptTypeId,
        ulong layoutId,
        ulong attachmentIdentity)
    {
        if (entityBits == 0)
            throw new ArgumentOutOfRangeException(nameof(entityBits));
        if (scriptTypeId == 0)
            throw new ArgumentOutOfRangeException(nameof(scriptTypeId));
        if (layoutId == 0)
            throw new ArgumentOutOfRangeException(nameof(layoutId));
        if (attachmentIdentity == 0)
            throw new ArgumentOutOfRangeException(nameof(attachmentIdentity));
        return new ScriptOwnerKey(
            ScriptOwnerKind.Script,
            entityBits,
            scriptTypeId,
            layoutId,
            attachmentIdentity,
            0);
    }

    internal static ScriptOwnerKey ForReference(ReferenceAttachment attachment)
    {
        if (!attachment.IsAttached)
            throw new InvalidOperationException("A packet owner requires an attached reference object.");
        return new ScriptOwnerKey(
            ScriptOwnerKind.Reference,
            attachment.EntityBits,
            attachment.TypeId,
            attachment.LayoutId,
            attachment.TableOwnerId,
            attachment.ReferenceId);
    }

    internal void Validate()
    {
        if (EntityBits == 0 || TypeId == 0 || LayoutId == 0)
            throw new InvalidDataException("Script packet owner identity contains a reserved zero value.");
        if (Kind == ScriptOwnerKind.Script)
        {
            if (TableOwnerId == 0 || ReferenceId != 0)
                throw new InvalidDataException("Script packet script-owner identity is not canonical.");
            return;
        }
        if (Kind != ScriptOwnerKind.Reference || TableOwnerId == 0 || ReferenceId == 0 ||
            ReferenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new InvalidDataException("Script packet reference-owner identity is not canonical.");
        }
    }

    public int CompareTo(ScriptOwnerKey other)
    {
        int comparison = Kind.CompareTo(other.Kind);
        if (comparison != 0) return comparison;
        comparison = EntityBits.CompareTo(other.EntityBits);
        if (comparison != 0) return comparison;
        comparison = TypeId.CompareTo(other.TypeId);
        if (comparison != 0) return comparison;
        comparison = LayoutId.CompareTo(other.LayoutId);
        if (comparison != 0) return comparison;
        comparison = TableOwnerId.CompareTo(other.TableOwnerId);
        return comparison != 0 ? comparison : ReferenceId.CompareTo(other.ReferenceId);
    }
}

internal readonly record struct ScriptPacketHeader(
    ScriptPacketOpcode Opcode,
    ScriptPacketFlags Flags,
    ScriptPacketStatus Status,
    uint UsedBytes,
    uint RequiredBytes,
    uint RecordCount,
    uint RecordsOffset,
    uint PayloadOffset,
    uint PayloadLength,
    ulong RequestId,
    ulong TransactionId,
    ulong StorageEpoch);

internal readonly record struct ScriptFetchQuery(
    ScriptOwnerKey Owner,
    ulong KnownOwnerRevision,
    uint FieldIdsOffset,
    ushort FieldCount,
    ScriptFetchFlags Flags);

internal readonly record struct ScriptOwnerSnapshot(
    ScriptOwnerKey Owner,
    ulong OwnerRevision,
    ulong FixedRevision,
    ulong GraphRevision,
    uint FixedOffset,
    uint FixedLength,
    uint DynamicOffset,
    uint DynamicCount,
    uint ReferencesOffset,
    uint ReferenceCount,
    uint CanonicalNameOffset,
    uint CanonicalNameLength);

internal readonly record struct ScriptDynamicFieldRecord(
    uint FieldId,
    ScriptDynamicEncoding Encoding,
    ScriptDynamicFieldFlags Flags,
    ulong FieldRevision,
    uint DataOffset,
    uint DataLength);

internal readonly record struct ScriptResolvedReferenceRecord(
    uint OccurrenceId,
    uint FieldId,
    uint WireOffset,
    ScriptResolvedReferenceRole Role,
    ScriptResolvedReferenceFlags Flags,
    ulong ReferenceId,
    ulong TableOwnerId,
    ulong TypeId,
    ulong LayoutId,
    ulong GcHandle,
    uint CanonicalNameOffset,
    uint CanonicalNameLength);

internal readonly record struct ScriptPatchOwnerRecord(
    ScriptOwnerKey Owner,
    ulong ExpectedOwnerRevision,
    uint PatchesOffset,
    uint PatchCount);

internal readonly record struct ScriptMutationPatchRecord(
    uint FieldId,
    ScriptMutationPatchFlags Flags,
    ulong ExpectedFieldRevision,
    uint ValueOffset,
    uint ValueLength);

internal readonly record struct ScriptOwnerRevisionRecord(
    ScriptOwnerKey Owner,
    ulong OwnerRevision,
    ulong FixedRevision,
    ulong GraphRevision,
    uint PatchResultsOffset,
    uint PatchResultCount);

internal readonly record struct ScriptPatchResultRecord(
    uint FieldId,
    ulong NewFieldRevision);

internal readonly record struct ScriptInstallHandleRequestRecord(
    ScriptOwnerKey Owner,
    ulong ExpectedGraphRevision,
    ulong CandidateHandle);

internal readonly record struct ScriptInstallHandleResultRecord(
    ulong WinnerHandle,
    ulong GraphRevision,
    ScriptInstallHandleResultFlags Flags);

internal readonly record struct ScriptPrepareRecord(
    ScriptOwnerKey Owner,
    ulong ExpectedOwnerRevision,
    ulong ExpectedGraphRevision,
    ulong ExternalTableOwnerId,
    uint PatchesOffset,
    uint PatchCount,
    uint NodesOffset,
    uint NodeCount,
    uint NodeFieldsOffset,
    uint NodeFieldCount);

internal readonly record struct ScriptAdoptNodeRecord(
    uint LocalId,
    uint DynamicStart,
    ulong ConcreteTypeId,
    ulong ExpectedLayoutId,
    uint FixedOffset,
    uint FixedLength,
    uint DynamicCount);

internal readonly record struct ScriptAdoptFieldRecord(
    uint LocalId,
    uint FieldId,
    uint DataOffset,
    uint DataLength,
    uint Flags);

internal readonly record struct ScriptPrepareReceiptRecord(
    ulong DigestLow,
    ulong DigestHigh,
    uint FetchBytes,
    uint AdoptedCount,
    uint RetiredCount,
    ScriptPrepareReceiptFlags Flags,
    ulong ExpirySerial,
    ulong PredictedOwnerRevision);

internal readonly record struct ScriptPreparedPlanRecord(
    ulong DigestLow,
    ulong DigestHigh,
    uint AdoptedOffset,
    uint AdoptedCount,
    uint RetiredOffset,
    uint RetiredCount);

internal readonly record struct ScriptAdoptionIdentityRecord(
    uint LocalId,
    ulong TableOwnerId,
    ulong ReferenceId,
    ulong TypeId,
    ulong LayoutId);

internal readonly record struct ScriptRetirementIdentityRecord(
    ulong TableOwnerId,
    ulong ReferenceId,
    ulong TypeId,
    ulong LayoutId,
    ulong GcHandle,
    ScriptRetirementReason Reason);

internal readonly record struct ScriptCommitBodyRecord(
    ulong PlanDigestLow,
    ulong PlanDigestHigh,
    ulong RetirementDigestLow,
    ulong RetirementDigestHigh,
    uint HandlesOffset,
    uint HandleCount,
    uint ValidatedRetiredCount,
    uint Flags);

internal readonly record struct ScriptCommitHandleRecord(
    uint LocalId,
    uint Flags,
    ulong Handle,
    ulong TableOwnerId,
    ulong ReferenceId,
    ulong TypeId,
    ulong LayoutId);

internal readonly record struct ScriptCommitReceiptRecord(
    ulong OwnerRevision,
    ulong FixedRevision,
    ulong GraphRevision,
    ulong TableOwnerId,
    uint AdoptedCount,
    uint RetiredCount,
    ulong TerminalDigest);

internal static class ScriptPacketWire
{
    internal const uint Magic = 0x50534341;
    internal const ushort AbiVersion = 2;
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
    internal const int DispatchPhaseEntrySize = 32;
    internal const int DispatchControlSize = 32;
    internal const int DispatchLifecycleEntrySize = 24;
    internal const int DispatchAttachmentEntrySize = 40;
    internal const int DispatchCollisionEntrySize = 48;
    internal const int DispatchTriggerEntrySize = 32;
    internal const int DispatchContactPoint3DSize = 32;
    internal const int DispatchContactPoint2DSize = 24;

    internal const int MaxPacketBytes = 16_777_216;
    internal const int MaxFixedBlobBytes = 65_552;
    internal const int MaxDynamicFieldBytes = 8_388_608;
    internal const int MaxOwnerBytes = 12_582_912;
    internal const int MaxUtf8Bytes = 4_096;
    internal const int MaxQueriesOrPatches = 4_096;
    internal const int MaxAdoptedNodes = 16_384;
    internal const int MaxPhaseEntries = 65_535;
    internal const int MaxCollectionElements = 1_048_576;
    internal const int MaxParseNesting = 64;

    private const ScriptPacketFlags KnownPacketFlags =
        ScriptPacketFlags.Response |
        ScriptPacketFlags.ResetCaches |
        ScriptPacketFlags.Unchanged |
        ScriptPacketFlags.Fatal;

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
        if (BinaryPrimitives.ReadUInt16LittleEndian(packet[4..]) != AbiVersion)
            throw new InvalidDataException("Script packet ABI version is not supported.");
        if (BinaryPrimitives.ReadUInt16LittleEndian(packet[6..]) != HeaderSize)
            throw new InvalidDataException("Script packet header size is not canonical.");

        ushort opcodeValue = BinaryPrimitives.ReadUInt16LittleEndian(packet[8..]);
        if (!Enum.IsDefined((ScriptPacketOpcode)opcodeValue))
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
            BinaryPrimitives.ReadUInt64LittleEndian(packet[56..]));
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
            BinaryPrimitives.ReadUInt64LittleEndian(source[40..]));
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
        if ((flags & ~(ScriptFetchFlags.Fixed | ScriptFetchFlags.AllDynamic |
            ScriptFetchFlags.ResolveReferences | ScriptFetchFlags.MetadataOnly)) != 0)
        {
            throw new InvalidDataException("Script fetch query carries unknown flags.");
        }
        return new ScriptFetchQuery(
            ReadOwnerKey(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[48..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[56..]),
            BinaryPrimitives.ReadUInt16LittleEndian(source[60..]),
            flags);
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[100..]));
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[20..]));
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
        if ((flags & ~(ScriptResolvedReferenceFlags.Null |
            ScriptResolvedReferenceFlags.HandlePresent |
            ScriptResolvedReferenceFlags.NamePresent)) != 0)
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[60..]));
    }

    internal static void WriteResolvedReference(
        Span<byte> destination,
        ScriptResolvedReferenceRecord record)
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

    internal static void WritePatchOwner(Span<byte> destination, ScriptPatchOwnerRecord record)
    {
        RequireDestination(destination, PatchOwnerSize, nameof(destination));
        destination[..PatchOwnerSize].Clear();
        WriteOwnerKey(destination, record.Owner);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[48..], record.ExpectedOwnerRevision);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[56..], record.PatchesOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[60..], record.PatchCount);
    }

    internal static ScriptPatchOwnerRecord ReadPatchOwner(ReadOnlySpan<byte> source)
    {
        RequireSource(source, PatchOwnerSize, nameof(source));
        return new ScriptPatchOwnerRecord(
            ReadOwnerKey(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[48..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[56..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[60..]));
    }

    internal static void WriteMutationPatch(Span<byte> destination, ScriptMutationPatchRecord record)
    {
        RequireDestination(destination, MutationPatchSize, nameof(destination));
        if (record.FieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(record));
        destination[..MutationPatchSize].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, record.FieldId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[4..], (uint)record.Flags);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.ExpectedFieldRevision);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[16..], record.ValueOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[20..], record.ValueLength);
    }

    internal static ScriptMutationPatchRecord ReadMutationPatch(ReadOnlySpan<byte> source)
    {
        RequireSource(source, MutationPatchSize, nameof(source));
        if (BinaryPrimitives.ReadUInt64LittleEndian(source[24..]) != 0)
            throw new InvalidDataException("Script mutation patch reserved bytes are nonzero.");
        uint fieldId = BinaryPrimitives.ReadUInt32LittleEndian(source);
        if (fieldId == 0)
            throw new InvalidDataException("Script mutation patch uses reserved field ID zero.");
        var flags = (ScriptMutationPatchFlags)BinaryPrimitives.ReadUInt32LittleEndian(source[4..]);
        if ((flags & ~ScriptMutationPatchFlags.DetachedReferenceIds) != 0)
            throw new InvalidDataException("Script mutation patch carries unknown flags.");
        return new ScriptMutationPatchRecord(
            fieldId,
            flags,
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[20..]));
    }

    internal static void WriteOwnerRevision(Span<byte> destination, ScriptOwnerRevisionRecord record)
    {
        RequireDestination(destination, OwnerRevisionSize, nameof(destination));
        destination[..OwnerRevisionSize].Clear();
        WriteOwnerKey(destination, record.Owner);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[48..], record.OwnerRevision);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[56..], record.FixedRevision);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[64..], record.GraphRevision);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[72..], record.PatchResultsOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[76..], record.PatchResultCount);
    }

    internal static ScriptOwnerRevisionRecord ReadOwnerRevision(ReadOnlySpan<byte> source)
    {
        RequireSource(source, OwnerRevisionSize, nameof(source));
        return new ScriptOwnerRevisionRecord(
            ReadOwnerKey(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[48..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[56..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[64..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[72..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[76..]));
    }

    internal static void WritePatchResult(Span<byte> destination, ScriptPatchResultRecord record)
    {
        RequireDestination(destination, PatchResultSize, nameof(destination));
        if (record.FieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(record));
        destination[..PatchResultSize].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, record.FieldId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.NewFieldRevision);
    }

    internal static ScriptPatchResultRecord ReadPatchResult(ReadOnlySpan<byte> source)
    {
        RequireSource(source, PatchResultSize, nameof(source));
        uint fieldId = BinaryPrimitives.ReadUInt32LittleEndian(source);
        if (fieldId == 0 || BinaryPrimitives.ReadUInt32LittleEndian(source[4..]) != 0)
            throw new InvalidDataException("Script patch result is not canonical.");
        return new ScriptPatchResultRecord(
            fieldId,
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]));
    }

    internal static void WriteInstallHandleRequest(
        Span<byte> destination,
        ScriptInstallHandleRequestRecord record)
    {
        RequireDestination(destination, InstallHandleRequestSize, nameof(destination));
        destination[..InstallHandleRequestSize].Clear();
        WriteOwnerKey(destination, record.Owner);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[48..], record.ExpectedGraphRevision);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[56..], record.CandidateHandle);
    }

    internal static ScriptInstallHandleRequestRecord ReadInstallHandleRequest(ReadOnlySpan<byte> source)
    {
        RequireSource(source, InstallHandleRequestSize, nameof(source));
        return new ScriptInstallHandleRequestRecord(
            ReadOwnerKey(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[48..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[56..]));
    }

    internal static void WriteInstallHandleResult(
        Span<byte> destination,
        ScriptInstallHandleResultRecord record)
    {
        RequireDestination(destination, InstallHandleResultSize, nameof(destination));
        destination[..InstallHandleResultSize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, record.WinnerHandle);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.GraphRevision);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[16..], (uint)record.Flags);
    }

    internal static ScriptInstallHandleResultRecord ReadInstallHandleResult(ReadOnlySpan<byte> source)
    {
        RequireSource(source, InstallHandleResultSize, nameof(source));
        if (BinaryPrimitives.ReadUInt32LittleEndian(source[20..]) != 0)
            throw new InvalidDataException("Script handle-install result reserved bytes are nonzero.");
        var flags = (ScriptInstallHandleResultFlags)BinaryPrimitives.ReadUInt32LittleEndian(source[16..]);
        if ((flags & ~(ScriptInstallHandleResultFlags.InstalledCandidate |
            ScriptInstallHandleResultFlags.ExistingWinner)) != 0)
        {
            throw new InvalidDataException("Script handle-install result carries unknown flags.");
        }
        return new ScriptInstallHandleResultRecord(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            flags);
    }

    internal static void WritePrepare(Span<byte> destination, ScriptPrepareRecord record)
    {
        RequireDestination(destination, PrepareSize, nameof(destination));
        destination[..PrepareSize].Clear();
        WriteOwnerKey(destination, record.Owner);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[48..], record.ExpectedOwnerRevision);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[56..], record.ExpectedGraphRevision);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[64..], record.ExternalTableOwnerId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[72..], record.PatchesOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[76..], record.PatchCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[80..], record.NodesOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[84..], record.NodeCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[88..], record.NodeFieldsOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[92..], record.NodeFieldCount);
    }

    internal static ScriptPrepareRecord ReadPrepare(ReadOnlySpan<byte> source)
    {
        RequireSource(source, PrepareSize, nameof(source));
        return new ScriptPrepareRecord(
            ReadOwnerKey(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[48..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[56..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[64..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[72..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[76..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[80..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[84..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[88..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[92..]));
    }

    internal static void WriteAdoptNode(Span<byte> destination, ScriptAdoptNodeRecord record)
    {
        RequireDestination(destination, AdoptNodeSize, nameof(destination));
        if (record.LocalId == 0)
            throw new ArgumentOutOfRangeException(nameof(record));
        destination[..AdoptNodeSize].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, record.LocalId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[4..], record.DynamicStart);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.ConcreteTypeId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], record.ExpectedLayoutId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[24..], record.FixedOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[28..], record.FixedLength);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[32..], record.DynamicCount);
    }

    internal static ScriptAdoptNodeRecord ReadAdoptNode(ReadOnlySpan<byte> source)
    {
        RequireSource(source, AdoptNodeSize, nameof(source));
        if (BinaryPrimitives.ReadUInt32LittleEndian(source[36..]) != 0)
            throw new InvalidDataException("Script adoption node reserved bytes are nonzero.");
        uint localId = BinaryPrimitives.ReadUInt32LittleEndian(source);
        if (localId == 0)
            throw new InvalidDataException("Script adoption node uses reserved local ID zero.");
        return new ScriptAdoptNodeRecord(
            localId,
            BinaryPrimitives.ReadUInt32LittleEndian(source[4..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[28..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[32..]));
    }

    internal static void WriteAdoptField(Span<byte> destination, ScriptAdoptFieldRecord record)
    {
        RequireDestination(destination, AdoptFieldSize, nameof(destination));
        if (record.LocalId == 0 || record.FieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(record));
        destination[..AdoptFieldSize].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, record.LocalId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[4..], record.FieldId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[8..], record.DataOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[12..], record.DataLength);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[16..], record.Flags);
    }

    internal static ScriptAdoptFieldRecord ReadAdoptField(ReadOnlySpan<byte> source)
    {
        RequireSource(source, AdoptFieldSize, nameof(source));
        if (BinaryPrimitives.ReadUInt32LittleEndian(source[20..]) != 0)
            throw new InvalidDataException("Script adoption field reserved bytes are nonzero.");
        uint localId = BinaryPrimitives.ReadUInt32LittleEndian(source);
        uint fieldId = BinaryPrimitives.ReadUInt32LittleEndian(source[4..]);
        if (localId == 0 || fieldId == 0)
            throw new InvalidDataException("Script adoption field uses a reserved zero identity.");
        return new ScriptAdoptFieldRecord(
            localId,
            fieldId,
            BinaryPrimitives.ReadUInt32LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[12..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[16..]));
    }

    internal static void WritePrepareReceipt(
        Span<byte> destination,
        ScriptPrepareReceiptRecord record)
    {
        RequireDestination(destination, PrepareReceiptSize, nameof(destination));
        destination[..PrepareReceiptSize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, record.DigestLow);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.DigestHigh);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[16..], record.FetchBytes);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[20..], record.AdoptedCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[24..], record.RetiredCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[28..], (uint)record.Flags);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[32..], record.ExpirySerial);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[40..], record.PredictedOwnerRevision);
    }

    internal static ScriptPrepareReceiptRecord ReadPrepareReceipt(ReadOnlySpan<byte> source)
    {
        RequireSource(source, PrepareReceiptSize, nameof(source));
        var flags = (ScriptPrepareReceiptFlags)BinaryPrimitives.ReadUInt32LittleEndian(source[28..]);
        if ((flags & ~(ScriptPrepareReceiptFlags.CreatedTable |
            ScriptPrepareReceiptFlags.NoTable |
            ScriptPrepareReceiptFlags.HasRetirements)) != 0)
        {
            throw new InvalidDataException("Script prepare receipt carries unknown flags.");
        }
        return new ScriptPrepareReceiptRecord(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[20..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[24..]),
            flags,
            BinaryPrimitives.ReadUInt64LittleEndian(source[32..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[40..]));
    }

    internal static void WritePreparedPlan(Span<byte> destination, ScriptPreparedPlanRecord record)
    {
        RequireDestination(destination, PreparedPlanSize, nameof(destination));
        destination[..PreparedPlanSize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, record.DigestLow);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.DigestHigh);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[16..], record.AdoptedOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[20..], record.AdoptedCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[24..], record.RetiredOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[28..], record.RetiredCount);
    }

    internal static ScriptPreparedPlanRecord ReadPreparedPlan(ReadOnlySpan<byte> source)
    {
        RequireSource(source, PreparedPlanSize, nameof(source));
        return new ScriptPreparedPlanRecord(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[20..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[28..]));
    }

    internal static void WriteAdoptionIdentity(
        Span<byte> destination,
        ScriptAdoptionIdentityRecord record)
    {
        RequireDestination(destination, AdoptionIdentitySize, nameof(destination));
        if (record.LocalId == 0)
            throw new ArgumentOutOfRangeException(nameof(record));
        destination[..AdoptionIdentitySize].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, record.LocalId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.TableOwnerId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], record.ReferenceId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[24..], record.TypeId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[32..], record.LayoutId);
    }

    internal static ScriptAdoptionIdentityRecord ReadAdoptionIdentity(ReadOnlySpan<byte> source)
    {
        RequireSource(source, AdoptionIdentitySize, nameof(source));
        uint localId = BinaryPrimitives.ReadUInt32LittleEndian(source);
        if (localId == 0 || BinaryPrimitives.ReadUInt32LittleEndian(source[4..]) != 0)
            throw new InvalidDataException("Script adoption identity is not canonical.");
        return new ScriptAdoptionIdentityRecord(
            localId,
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[32..]));
    }

    internal static void WriteRetirementIdentity(
        Span<byte> destination,
        ScriptRetirementIdentityRecord record)
    {
        RequireDestination(destination, RetirementIdentitySize, nameof(destination));
        destination[..RetirementIdentitySize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, record.TableOwnerId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.ReferenceId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], record.TypeId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[24..], record.LayoutId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[32..], record.GcHandle);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[40..], (uint)record.Reason);
    }

    internal static ScriptRetirementIdentityRecord ReadRetirementIdentity(ReadOnlySpan<byte> source)
    {
        RequireSource(source, RetirementIdentitySize, nameof(source));
        uint reasonValue = BinaryPrimitives.ReadUInt32LittleEndian(source[40..]);
        if (reasonValue > (uint)ScriptRetirementReason.PlayExit ||
            BinaryPrimitives.ReadUInt32LittleEndian(source[44..]) != 0)
        {
            throw new InvalidDataException("Script retirement identity is not canonical.");
        }
        return new ScriptRetirementIdentityRecord(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[32..]),
            (ScriptRetirementReason)reasonValue);
    }

    internal static void WriteCommitBody(Span<byte> destination, ScriptCommitBodyRecord record)
    {
        RequireDestination(destination, CommitBodySize, nameof(destination));
        destination[..CommitBodySize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, record.PlanDigestLow);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.PlanDigestHigh);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], record.RetirementDigestLow);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[24..], record.RetirementDigestHigh);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[32..], record.HandlesOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[36..], record.HandleCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[40..], record.ValidatedRetiredCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[44..], record.Flags);
    }

    internal static ScriptCommitBodyRecord ReadCommitBody(ReadOnlySpan<byte> source)
    {
        RequireSource(source, CommitBodySize, nameof(source));
        return new ScriptCommitBodyRecord(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[32..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[36..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[40..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[44..]));
    }

    internal static void WriteCommitHandle(Span<byte> destination, ScriptCommitHandleRecord record)
    {
        RequireDestination(destination, CommitHandleSize, nameof(destination));
        if (record.LocalId == 0 || record.Handle == 0)
            throw new ArgumentOutOfRangeException(nameof(record));
        destination[..CommitHandleSize].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, record.LocalId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[4..], record.Flags);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.Handle);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], record.TableOwnerId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[24..], record.ReferenceId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[32..], record.TypeId);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[40..], record.LayoutId);
    }

    internal static ScriptCommitHandleRecord ReadCommitHandle(ReadOnlySpan<byte> source)
    {
        RequireSource(source, CommitHandleSize, nameof(source));
        uint localId = BinaryPrimitives.ReadUInt32LittleEndian(source);
        ulong handle = BinaryPrimitives.ReadUInt64LittleEndian(source[8..]);
        if (localId == 0 || handle == 0)
            throw new InvalidDataException("Script commit handle uses a reserved zero identity.");
        return new ScriptCommitHandleRecord(
            localId,
            BinaryPrimitives.ReadUInt32LittleEndian(source[4..]),
            handle,
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[32..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[40..]));
    }

    internal static void WriteCommitReceipt(
        Span<byte> destination,
        ScriptCommitReceiptRecord record)
    {
        RequireDestination(destination, CommitReceiptSize, nameof(destination));
        destination[..CommitReceiptSize].Clear();
        BinaryPrimitives.WriteUInt64LittleEndian(destination, record.OwnerRevision);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[8..], record.FixedRevision);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[16..], record.GraphRevision);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[24..], record.TableOwnerId);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[32..], record.AdoptedCount);
        BinaryPrimitives.WriteUInt32LittleEndian(destination[36..], record.RetiredCount);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[40..], record.TerminalDigest);
    }

    internal static ScriptCommitReceiptRecord ReadCommitReceipt(ReadOnlySpan<byte> source)
    {
        RequireSource(source, CommitReceiptSize, nameof(source));
        return new ScriptCommitReceiptRecord(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[32..]),
            BinaryPrimitives.ReadUInt32LittleEndian(source[36..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[40..]));
    }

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
    }

    internal static ScriptDispatchPhaseEntry ReadDispatchPhaseEntry(ReadOnlySpan<byte> source)
    {
        RequireSource(source, DispatchPhaseEntrySize, nameof(source));
        if (BinaryPrimitives.ReadUInt32LittleEndian(source[28..]) != 0)
            throw new InvalidDataException("Dispatch phase entry reserved bytes are nonzero.");
        return new ScriptDispatchPhaseEntry(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            (ScriptDispatchEntryFlags)BinaryPrimitives.ReadUInt32LittleEndian(source[24..]));
    }

    internal static ScriptDispatchPhaseEntry[] ReadDispatchPhaseEntries(
        ReadOnlySpan<byte> packet,
        ScriptDispatchPhaseRecord phase)
    {
        if (phase.EntryCount > MaxPhaseEntries)
            throw new InvalidDataException("Dispatch phase entry count exceeds the ABI limit.");
        ReadOnlySpan<byte> records = SliceRecords(
            packet,
            phase.EntriesOffset,
            phase.EntryCount,
            DispatchPhaseEntrySize,
            "dispatch phase entries");
        var entries = new ScriptDispatchPhaseEntry[phase.EntryCount];
        for (int index = 0; index < entries.Length; index++)
        {
            ScriptDispatchPhaseEntry entry = ReadDispatchPhaseEntry(
                records.Slice(index * DispatchPhaseEntrySize));
            ValidateDispatchEntry(entry, phase.Phase, validatePhase: true);
            entries[index] = entry;
        }
        return entries;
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
        if (kindValue > (ushort)ScriptDispatchControlKind.BindAttachment ||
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
    }

    private static void ValidateDispatchControl(ScriptDispatchControlRecord record)
    {
        if (record.DispatchSerial == 0)
            throw new InvalidDataException("Dispatch control uses reserved serial zero.");
        if (record.EntryCount > MaxPhaseEntries)
            throw new InvalidDataException("Dispatch control entry count exceeds the ABI limit.");
        bool emptyKind = record.Kind is ScriptDispatchControlKind.BeginFrame or
            ScriptDispatchControlKind.EndFrame or ScriptDispatchControlKind.PumpEvents;
        bool entityDestroyedKind = record.Kind == ScriptDispatchControlKind.EntityDestroyed;
        bool lifecycleKind = record.Kind is ScriptDispatchControlKind.BindAttachment or
            ScriptDispatchControlKind.Awake or
            ScriptDispatchControlKind.Enable or ScriptDispatchControlKind.Disable or
            ScriptDispatchControlKind.Destroy;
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
