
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
    ApplicationQuit = 14,
    ApplicationFocusGained = 15,
    ApplicationFocusLost = 16,
    InvokeMethod = 17,
    InputFixedStep = 18,
    InputProviders = 19,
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
    ScriptDispatchEntryFlags Flags,
    ScriptFixedBlob FixedBlob = default);

/// <summary>
/// Where one script's fixed-size fields live in native memory, valid while the
/// process-wide blob generation still equals <see cref="Generation"/>. A zero
/// generation carries no blob.
/// </summary>
internal readonly record struct ScriptFixedBlob(ulong Address, uint Length, ulong Generation);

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
