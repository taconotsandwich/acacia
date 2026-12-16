using System.Buffers.Binary;

namespace Acacia.Engine;

internal static partial class ScriptPacketWire
{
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[60..])
        );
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[20..])
        );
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[76..])
        );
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
        return new ScriptPatchResultRecord(fieldId, BinaryPrimitives.ReadUInt64LittleEndian(source[8..]));
    }

    internal static void WriteInstallHandleRequest(Span<byte> destination, ScriptInstallHandleRequestRecord record)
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
            BinaryPrimitives.ReadUInt64LittleEndian(source[56..])
        );
    }

    internal static void WriteInstallHandleResult(Span<byte> destination, ScriptInstallHandleResultRecord record)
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
        if (
            (
                flags
                & ~(ScriptInstallHandleResultFlags.InstalledCandidate | ScriptInstallHandleResultFlags.ExistingWinner)
            ) != 0
        )
        {
            throw new InvalidDataException("Script handle-install result carries unknown flags.");
        }
        return new ScriptInstallHandleResultRecord(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            flags
        );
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[92..])
        );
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[32..])
        );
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[16..])
        );
    }

    internal static void WritePrepareReceipt(Span<byte> destination, ScriptPrepareReceiptRecord record)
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
        if (
            (
                flags
                & ~(
                    ScriptPrepareReceiptFlags.CreatedTable
                    | ScriptPrepareReceiptFlags.NoTable
                    | ScriptPrepareReceiptFlags.HasRetirements
                )
            ) != 0
        )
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
            BinaryPrimitives.ReadUInt64LittleEndian(source[40..])
        );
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[28..])
        );
    }

    internal static void WriteAdoptionIdentity(Span<byte> destination, ScriptAdoptionIdentityRecord record)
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
            BinaryPrimitives.ReadUInt64LittleEndian(source[32..])
        );
    }

    internal static void WriteRetirementIdentity(Span<byte> destination, ScriptRetirementIdentityRecord record)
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
        if (
            reasonValue > (uint)ScriptRetirementReason.PlayExit
            || BinaryPrimitives.ReadUInt32LittleEndian(source[44..]) != 0
        )
        {
            throw new InvalidDataException("Script retirement identity is not canonical.");
        }
        return new ScriptRetirementIdentityRecord(
            BinaryPrimitives.ReadUInt64LittleEndian(source),
            BinaryPrimitives.ReadUInt64LittleEndian(source[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[16..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[24..]),
            BinaryPrimitives.ReadUInt64LittleEndian(source[32..]),
            (ScriptRetirementReason)reasonValue
        );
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
            BinaryPrimitives.ReadUInt32LittleEndian(source[44..])
        );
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
            BinaryPrimitives.ReadUInt64LittleEndian(source[40..])
        );
    }

    internal static void WriteCommitReceipt(Span<byte> destination, ScriptCommitReceiptRecord record)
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
            BinaryPrimitives.ReadUInt64LittleEndian(source[40..])
        );
    }
}
