using System.Buffers.Binary;
using System.IO.Hashing;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Threading;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal readonly record struct ScriptDigest128(ulong Low, ulong High)
{
    internal bool IsZero => Low == 0 && High == 0;
}

internal static class ScriptTransactionDigests
{
    private const ulong NonzeroFallback = 0xa5a55a5ad3c4b2e1;
    private static ReadOnlySpan<byte> PlanDomain => "acacia-script-plan-v1\0"u8;
    private static ReadOnlySpan<byte> RetirementDomain =>
        "acacia-script-retirement-ack-v1\0"u8;
    private static ReadOnlySpan<byte> TerminalDomain => "acacia-script-terminal-v1\0"u8;

    internal static ScriptDigest128 Plan(
        ulong tableOwnerId,
        ReadOnlySpan<byte> fixedBytes,
        IReadOnlyList<KeyValuePair<string, ReadOnlyMemory<byte>>> dynamicFields,
        IReadOnlyList<ScriptAdoptionIdentityRecord> adoptions,
        IReadOnlyList<ScriptRetirementIdentityRecord> retirements)
    {
        ArgumentNullException.ThrowIfNull(dynamicFields);
        ArgumentNullException.ThrowIfNull(adoptions);
        ArgumentNullException.ThrowIfNull(retirements);
        using var stream = new MemoryStream();
        stream.Write(PlanDomain);
        WriteU64(stream, tableOwnerId);
        WriteBytes(stream, fixedBytes);
        KeyValuePair<byte[], ReadOnlyMemory<byte>>[] ordered = dynamicFields
            .Select(field => new KeyValuePair<byte[], ReadOnlyMemory<byte>>(
                ScriptReferenceWireEncoding.StrictUtf8.GetBytes(field.Key),
                field.Value))
            .OrderBy(static field => field.Key, ByteArrayComparer.Instance)
            .ToArray();
        WriteU32(stream, checked((uint)ordered.Length));
        foreach (KeyValuePair<byte[], ReadOnlyMemory<byte>> field in ordered)
        {
            WriteBytes(stream, field.Key);
            WriteBytes(stream, field.Value.Span);
        }
        WriteU32(stream, checked((uint)adoptions.Count));
        foreach (ScriptAdoptionIdentityRecord adoption in adoptions)
            WriteAdoption(stream, adoption);
        WriteU32(stream, checked((uint)retirements.Count));
        foreach (ScriptRetirementIdentityRecord retirement in retirements)
            WriteRetirement(stream, retirement);
        return Hash(stream);
    }

    internal static ScriptDigest128 RetirementAcknowledgement(
        ScriptDigest128 plan,
        IReadOnlyList<ScriptRetirementIdentityRecord> retirements)
    {
        ArgumentNullException.ThrowIfNull(retirements);
        using var stream = new MemoryStream();
        stream.Write(RetirementDomain);
        WriteU64(stream, plan.Low);
        WriteU64(stream, plan.High);
        WriteU32(stream, checked((uint)retirements.Count));
        foreach (ScriptRetirementIdentityRecord retirement in retirements)
            WriteRetirement(stream, retirement);
        return Hash(stream);
    }

    internal static ulong Terminal(
        ScriptDigest128 plan,
        ulong ownerRevision,
        ulong fixedRevision,
        ulong graphRevision,
        ulong tableOwnerId,
        uint adoptedCount,
        uint retiredCount)
    {
        using var stream = new MemoryStream();
        stream.Write(TerminalDomain);
        WriteU64(stream, plan.Low);
        WriteU64(stream, plan.High);
        WriteU64(stream, ownerRevision);
        WriteU64(stream, fixedRevision);
        WriteU64(stream, graphRevision);
        WriteU64(stream, tableOwnerId);
        WriteU32(stream, adoptedCount);
        WriteU32(stream, retiredCount);
        ScriptDigest128 digest = Hash(stream);
        ulong folded = digest.Low ^ BitOperations.RotateLeft(digest.High, 1);
        return folded == 0 ? NonzeroFallback : folded;
    }

    private static void WriteAdoption(Stream stream, ScriptAdoptionIdentityRecord adoption)
    {
        WriteU32(stream, adoption.LocalId);
        WriteU64(stream, adoption.TableOwnerId);
        WriteU64(stream, adoption.ReferenceId);
        WriteU64(stream, adoption.TypeId);
        WriteU64(stream, adoption.LayoutId);
    }

    private static void WriteRetirement(Stream stream, ScriptRetirementIdentityRecord retirement)
    {
        WriteU64(stream, retirement.TableOwnerId);
        WriteU64(stream, retirement.ReferenceId);
        WriteU64(stream, retirement.TypeId);
        WriteU64(stream, retirement.LayoutId);
        WriteU64(stream, retirement.GcHandle);
        WriteU32(stream, (uint)retirement.Reason);
    }

    private static void WriteBytes(Stream stream, ReadOnlySpan<byte> bytes)
    {
        WriteU32(stream, checked((uint)bytes.Length));
        stream.Write(bytes);
    }

    private static void WriteU32(Stream stream, uint value)
    {
        Span<byte> bytes = stackalloc byte[sizeof(uint)];
        BinaryPrimitives.WriteUInt32LittleEndian(bytes, value);
        stream.Write(bytes);
    }

    private static void WriteU64(Stream stream, ulong value)
    {
        Span<byte> bytes = stackalloc byte[sizeof(ulong)];
        BinaryPrimitives.WriteUInt64LittleEndian(bytes, value);
        stream.Write(bytes);
    }

    private static ScriptDigest128 Hash(MemoryStream stream)
    {
        UInt128 hash = XxHash128.HashToUInt128(
            stream.GetBuffer().AsSpan(0, checked((int)stream.Length)));
        return new ScriptDigest128((ulong)hash, (ulong)(hash >> 64));
    }

    private sealed class ByteArrayComparer : IComparer<byte[]>
    {
        internal static ByteArrayComparer Instance { get; } = new();

        public int Compare(byte[]? left, byte[]? right)
        {
            if (ReferenceEquals(left, right))
                return 0;
            if (left is null)
                return -1;
            if (right is null)
                return 1;
            return left.AsSpan().SequenceCompareTo(right);
        }
    }
}

internal static partial class ScriptReferenceTransaction
{
    private sealed class PendingHandle
    {
        internal PendingHandle(
            ScriptAdoptionNodeData node,
            ScriptAdoptionIdentityRecord identity,
            ManagedGCHandle handle,
            ulong value)
        {
            Node = node;
            Identity = identity;
            Handle = handle;
            Value = value;
        }

        internal ScriptAdoptionNodeData Node { get; }
        internal ScriptAdoptionIdentityRecord Identity { get; }
        internal ManagedGCHandle Handle { get; }
        internal ulong Value { get; }
        internal bool NativeOwns { get; set; }
    }

    private static long s_requestId;

    internal static ulong Execute(
        ScriptOwnerKey owner,
        ScriptReferenceCapturedMutation mutation,
        ScriptPacketTransport? transport = null)
    {
        owner.Validate();
        ArgumentNullException.ThrowIfNull(mutation);
        ValidateSource(owner, mutation);
        ScriptOwnerCache.FlushImplicitWriteBatchBoundary();
        ScriptPacketTransport packetTransport = transport ?? ScriptPacketTransport.Shared;
        ScriptOwnerCache cache = ScriptOwnerCache.For(owner, packetTransport);
        List<ScriptFieldPatch> patches = BuildPatches(cache, mutation);
        List<ScriptAdoptionNodeData> nodes = BuildNodes(mutation);

        ScriptPacketRequest prepareRequest = ScriptPacketRequests.Prepare(
            owner,
            cache.OwnerRevision,
            cache.GraphRevision,
            mutation.ExternalTableOwnerId,
            patches,
            nodes,
            NextRequestId());
        ulong transactionId = 0;
        var pendingHandles = new List<PendingHandle>(nodes.Count);
        bool retainHandles = false;
        try
        {
            ScriptPrepareReceiptRecord receipt;
            try
            {
                using ScriptPacketResponse response = packetTransport.Send(prepareRequest);
                response.ThrowIfFailed("Script reference prepare");
                transactionId = response.Header.TransactionId;
                receipt = ParsePrepareReceipt(response, nodes.Count);
                ScriptOwnerCache.ObserveStorageEpoch(
                    response.Header.StorageEpoch,
                    reset: (response.Header.Flags & ScriptPacketFlags.ResetCaches) != 0);
            }
            catch (ScriptPacketException error) when (!error.Fatal)
            {
                throw;
            }
            catch (Exception error)
            {
                ScriptOwnerCache.EvictAll();
                throw FatalTransaction(
                    owner,
                    "Script reference PREPARE response could not be observed safely",
                    [error]);
            }

            PreparedPlan plan;
            try
            {
                using ScriptPacketResponse response = packetTransport.Send(
                    ScriptPacketRequests.TransactionHeader(
                        ScriptPacketOpcode.FetchPrepared,
                        NextRequestId(),
                        transactionId),
                    checked((int)receipt.FetchBytes));
                response.ThrowIfFailed("Script reference prepared-plan fetch");
                plan = ParsePreparedPlan(response, receipt, nodes, owner.EntityBits);
                ScriptOwnerCache.ObserveStorageEpoch(
                    response.Header.StorageEpoch,
                    reset: (response.Header.Flags & ScriptPacketFlags.ResetCaches) != 0);
            }
            catch (ScriptPacketException error) when (!error.Fatal)
            {
                throw;
            }
            catch (Exception error)
            {
                ScriptOwnerCache.EvictAll();
                throw FatalTransaction(
                    owner,
                    "Script reference FETCH_PREPARED response could not be observed safely",
                    [error]);
            }

            BindAndAllocate(owner.EntityBits, nodes, plan.Adoptions, pendingHandles);
            foreach (ScriptRetirementIdentityRecord retirement in plan.Retirements)
                ScriptReferenceHandleRegistry.ValidateRetirement(retirement, owner.EntityBits);
            ScriptDigest128 planDigest = new(receipt.DigestLow, receipt.DigestHigh);
            ScriptDigest128 retirementDigest =
                ScriptTransactionDigests.RetirementAcknowledgement(
                    planDigest,
                    plan.Retirements);
            ScriptCommitHandleRecord[] handles = pendingHandles
                .Select(handle => new ScriptCommitHandleRecord(
                    handle.Identity.LocalId,
                    0,
                    handle.Value,
                    handle.Identity.TableOwnerId,
                    handle.Identity.ReferenceId,
                    handle.Identity.TypeId,
                    handle.Identity.LayoutId))
                .ToArray();
            uint handlesOffset = handles.Length == 0
                ? 0
                : checked((uint)ScriptPacketWire.Align8(
                    ScriptPacketWire.HeaderSize + ScriptPacketWire.CommitBodySize));
            var body = new ScriptCommitBodyRecord(
                planDigest.Low,
                planDigest.High,
                retirementDigest.Low,
                retirementDigest.High,
                handlesOffset,
                checked((uint)handles.Length),
                checked((uint)plan.Retirements.Length),
                0);
            ScriptPacketRequest commitRequest = ScriptPacketRequests.Commit(
                body,
                handles,
                NextRequestId(),
                transactionId);
            ScriptPacketResponse commitResponse;
            try
            {
                commitResponse = packetTransport.Send(commitRequest);
            }
            catch (Exception error)
            {
                retainHandles = true;
                var failures = new List<Exception> { error };
                foreach (PendingHandle pending in pendingHandles)
                {
                    pending.NativeOwns = true;
                    try
                    {
                        ScriptReferenceHandleRegistry.QuarantineNativeOwned(
                            AdoptedOwner(owner.EntityBits, pending.Identity),
                            pending.Node.Reference,
                            pending.Handle,
                            pending.Value);
                    }
                    catch (Exception quarantineFailure)
                    {
                        failures.Add(quarantineFailure);
                    }
                }
                ScriptOwnerCache.EvictAll();
                throw FatalTransaction(
                    owner,
                    "Script reference COMMIT outcome is ambiguous; retained all proposed handles",
                    failures);
            }

            using (commitResponse)
            {
                if (commitResponse.Header.Status != ScriptPacketStatus.Ok)
                {
                    commitResponse.ThrowIfFailed("Script reference commit");
                    throw new InvalidDataException("Failed COMMIT response did not throw.");
                }

                retainHandles = true;
                foreach (PendingHandle pending in pendingHandles)
                    pending.NativeOwns = true;

                var committedFailures = new List<Exception>();
                ScriptCommitReceiptRecord commitReceipt = default;
                try
                {
                    if (commitResponse.Header.StorageEpoch == 0)
                    {
                        throw new InvalidDataException(
                            "Committed reference transaction returned storage epoch zero.");
                    }
                    ScriptOwnerCache.ObserveStorageEpoch(
                        commitResponse.Header.StorageEpoch,
                        reset: true);
                    commitReceipt = ParseCommitReceipt(
                        commitResponse,
                        planDigest,
                        plan.Adoptions.Length,
                        plan.Retirements.Length);
                }
                catch (Exception error)
                {
                    committedFailures.Add(error);
                }

                ReconcileCommittedState(
                    owner,
                    nodes,
                    pendingHandles,
                    plan.Retirements,
                    committedFailures);
                if (committedFailures.Count != 0)
                {
                    throw FatalTransaction(
                        owner,
                        "Committed reference transaction could not be reconciled safely",
                        committedFailures);
                }
                return commitReceipt.TableOwnerId;
            }
        }
        catch (Exception error)
        {
            if (!retainHandles &&
                (error is IScriptDispatchFatal or ScriptPacketException { Fatal: true }))
            {
                ScriptOwnerCache.EvictAll();
            }
            Exception? abortError = null;
            if (!retainHandles && transactionId != 0)
            {
                try
                {
                    using ScriptPacketResponse abort = packetTransport.Send(
                        ScriptPacketRequests.TransactionHeader(
                            ScriptPacketOpcode.Abort,
                            NextRequestId(),
                            transactionId));
                    abort.ThrowIfFailed("Script reference abort");
                    RequireHeaderOnly(abort, "ABORT");
                    ScriptOwnerCache.ObserveStorageEpoch(
                        abort.Header.StorageEpoch,
                        reset: (abort.Header.Flags & ScriptPacketFlags.ResetCaches) != 0);
                }
                catch (Exception abortFailure)
                {
                    ScriptOwnerCache.EvictAll();
                    abortError = abortFailure;
                }
            }
            var cleanupErrors = new List<Exception>();
            foreach (PendingHandle pending in pendingHandles)
            {
                if (pending.NativeOwns)
                    continue;
                try
                {
                    if (pending.Node.Reference.AcaciaReferenceAttachment.IsAttached)
                    {
                        pending.Node.Reference.InvalidateAcaciaReference(
                            owner.EntityBits,
                            pending.Identity.TableOwnerId,
                            pending.Identity.ReferenceId,
                            pending.Identity.TypeId,
                            pending.Identity.LayoutId);
                    }
                }
                catch (Exception cleanupFailure)
                {
                    cleanupErrors.Add(cleanupFailure);
                }
                try
                {
                    pending.Handle.Free();
                }
                catch (Exception cleanupFailure)
                {
                    cleanupErrors.Add(cleanupFailure);
                }
            }
            if (abortError is null && cleanupErrors.Count == 0)
            {
                if (error is ScriptPacketException { Fatal: true })
                {
                    throw FatalTransaction(
                        owner,
                        "Script reference transaction received a fatal native response",
                        [error]);
                }
                if (error is InvalidDataException or OverflowException)
                {
                    throw FatalTransaction(
                        owner,
                        "Script reference transaction response violated the trusted packet contract",
                        [error]);
                }
                throw;
            }
            var failures = new List<Exception> { error };
            if (abortError is not null)
                failures.Add(abortError);
            failures.AddRange(cleanupErrors);
            throw FatalTransaction(
                owner,
                "Script reference transaction failed and cleanup was not clean",
                failures);
        }
    }

    private static void ReconcileCommittedState(
        ScriptOwnerKey owner,
        IReadOnlyList<ScriptAdoptionNodeData> nodes,
        IReadOnlyList<PendingHandle> pendingHandles,
        IReadOnlyList<ScriptRetirementIdentityRecord> retirements,
        List<Exception> failures)
    {
        try
        {
            ScriptOwnerCache.EvictAllPreservingStorageEpoch();
        }
        catch (Exception error)
        {
            failures.Add(error);
        }
        foreach (ScriptRetirementIdentityRecord retirement in retirements)
        {
            try
            {
                ScriptReferenceHandleRegistry.Retire(retirement, owner.EntityBits);
            }
            catch (Exception error)
            {
                failures.Add(error);
            }
        }
        foreach (PendingHandle pending in pendingHandles)
        {
            try
            {
                ScriptReferenceHandleRegistry.RegisterCommitted(
                    AdoptedOwner(owner.EntityBits, pending.Identity),
                    pending.Node.Reference,
                    pending.Handle,
                    pending.Value);
            }
            catch (Exception error)
            {
                failures.Add(error);
            }
        }
        foreach (ScriptAdoptionNodeData node in nodes)
        {
            try
            {
                node.Reference.ClearAcaciaReferenceScratch();
            }
            catch (Exception error)
            {
                failures.Add(error);
            }
        }
    }

    private static ScriptOwnerKey AdoptedOwner(
        ulong entityBits,
        ScriptAdoptionIdentityRecord identity)
        => new(
            ScriptOwnerKind.Reference,
            entityBits,
            identity.TypeId,
            identity.LayoutId,
            identity.TableOwnerId,
            identity.ReferenceId);

    private static ScriptDispatchFatalException FatalTransaction(
        ScriptOwnerKey owner,
        string message,
        IReadOnlyList<Exception> failures)
    {
        string details = string.Join(
            " | ",
            failures.Select(static error => $"{error.GetType().Name}: {error.Message}"));
        string ownerText =
            $"owner {owner.Kind} entity 0x{owner.EntityBits:X16} type 0x{owner.TypeId:X16}";
        return new ScriptDispatchFatalException(
            details.Length == 0
                ? $"{message} ({ownerText})."
                : $"{message} ({ownerText}): {details}");
    }

    private static List<ScriptFieldPatch> BuildPatches(
        ScriptOwnerCache cache,
        ScriptReferenceCapturedMutation mutation)
    {
        var patches = new List<ScriptFieldPatch>(mutation.Patches.Length);
        foreach (ScriptReferenceCapturedPatch captured in mutation.Patches)
        {
            ulong revision;
            ReadOnlySpan<byte> current;
            if (captured.FixedOffset >= 0)
            {
                current = cache.ReadFixedBytes(
                    captured.FieldId,
                    captured.FixedOffset,
                    captured.ExpectedPrevious.Length).Span;
                revision = cache.FixedRevision;
            }
            else
            {
                ScriptCachedDynamicField dynamic = cache.DynamicField(captured.FieldId);
                current = dynamic.Bytes;
                revision = dynamic.Revision;
            }
            if (!current.SequenceEqual(captured.ExpectedPrevious.AsSpan()))
            {
                throw new InvalidOperationException(
                    $"Serialized field '{captured.FieldName}' changed before reference prepare.");
            }
            patches.Add(new ScriptFieldPatch(
                captured.FieldId,
                revision,
                ScriptMutationPatchFlags.DetachedReferenceIds,
                captured.DetachedReplacement.ToArray()));
        }
        return patches;
    }
}
