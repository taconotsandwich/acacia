using System.Runtime.InteropServices;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal static partial class ScriptReferenceTransaction
{
    private static List<ScriptAdoptionNodeData> BuildNodes(ScriptReferenceCapturedMutation mutation)
    {
        var nodes = new List<ScriptAdoptionNodeData>(mutation.Nodes.Length);
        for (int index = 0; index < mutation.Nodes.Length; index++)
        {
            ScriptReferenceCapturedMutationNode node = mutation.Nodes[index];
            if (
                node.LocalReferenceId != index + 1
                || !node.Reference.AcaciaReferenceAttachment.IsDetached
                || node.Reference.AcaciaReferenceTypeId != node.ConcreteTypeId
                || node.Reference.AcaciaReferenceLayoutId == 0
            )
            {
                throw new InvalidOperationException(
                    $"Detached adoption node {node.LocalReferenceId} has invalid woven identity."
                );
            }
            ScriptAdoptionFieldData[] fields = node
                .DynamicFields.OrderBy(static field => field.FieldId)
                .Select(field => new ScriptAdoptionFieldData(field.FieldId, 0, field.Data.ToArray()))
                .ToArray();
            nodes.Add(
                new ScriptAdoptionNodeData(
                    checked((uint)node.LocalReferenceId),
                    node.ConcreteTypeId,
                    node.Reference.AcaciaReferenceLayoutId,
                    node.FixedBlob.ToArray(),
                    fields,
                    node.Reference
                )
            );
        }
        return nodes;
    }

    private static ScriptPrepareReceiptRecord ParsePrepareReceipt(ScriptPacketResponse response, int expectedAdoptions)
    {
        ReadOnlySpan<byte> records = response.TopRecords(ScriptPacketWire.PrepareReceiptSize);
        if (
            response.Header.RecordCount != 1
            || response.Header.UsedBytes != ScriptPacketWire.HeaderSize + ScriptPacketWire.PrepareReceiptSize
            || response.Header.PayloadOffset != 0
            || response.Header.PayloadLength != 0
        )
        {
            throw new InvalidDataException("PREPARE receipt is not canonical.");
        }
        ScriptPrepareReceiptRecord receipt = ScriptPacketWire.ReadPrepareReceipt(records);
        if (
            (receipt.DigestLow == 0 && receipt.DigestHigh == 0)
            || receipt.FetchBytes < ScriptPacketWire.HeaderSize + ScriptPacketWire.PreparedPlanSize
            || receipt.FetchBytes > ScriptPacketWire.MaxPacketBytes
            || receipt.AdoptedCount > checked((uint)expectedAdoptions)
            || receipt.ExpirySerial == 0
            || receipt.PredictedOwnerRevision == 0
        )
        {
            throw new InvalidDataException("PREPARE receipt contains invalid transaction metadata.");
        }
        bool hasRetirements = (receipt.Flags & ScriptPrepareReceiptFlags.HasRetirements) != 0;
        if (
            (receipt.Flags & ScriptPrepareReceiptFlags.CreatedTable) != 0
            && (receipt.Flags & ScriptPrepareReceiptFlags.NoTable) != 0
        )
        {
            throw new InvalidDataException("PREPARE receipt cannot mark both created-table and no-table state.");
        }
        if (hasRetirements != (receipt.RetiredCount != 0))
            throw new InvalidDataException("PREPARE retirement flag disagrees with its count.");
        return receipt;
    }

    private static PreparedPlan ParsePreparedPlan(
        ScriptPacketResponse response,
        ScriptPrepareReceiptRecord receipt,
        IReadOnlyList<ScriptAdoptionNodeData> nodes,
        ulong entityBits
    )
    {
        if (response.Header.UsedBytes != receipt.FetchBytes)
            throw new InvalidDataException("FETCH_PREPARED used bytes disagree with PREPARE.");
        ReadOnlySpan<byte> records = response.TopRecords(ScriptPacketWire.PreparedPlanSize);
        if (response.Header.RecordCount != 1)
            throw new InvalidDataException("FETCH_PREPARED must contain one plan record.");
        ScriptPreparedPlanRecord record = ScriptPacketWire.ReadPreparedPlan(records);
        if (
            record.DigestLow != receipt.DigestLow
            || record.DigestHigh != receipt.DigestHigh
            || record.AdoptedCount != receipt.AdoptedCount
            || record.RetiredCount != receipt.RetiredCount
        )
        {
            throw new InvalidDataException("FETCH_PREPARED plan disagrees with PREPARE.");
        }
        ReadOnlySpan<byte> packet = response.UsedBytes;
        ReadOnlySpan<byte> adoptionBytes = ScriptPacketWire.SliceRecords(
            packet,
            record.AdoptedOffset,
            record.AdoptedCount,
            ScriptPacketWire.AdoptionIdentitySize,
            "prepared adoptions"
        );
        ReadOnlySpan<byte> retirementBytes = ScriptPacketWire.SliceRecords(
            packet,
            record.RetiredOffset,
            record.RetiredCount,
            ScriptPacketWire.RetirementIdentitySize,
            "prepared retirements"
        );
        int cursor = ScriptPacketWire.Align8(ScriptPacketWire.HeaderSize + ScriptPacketWire.PreparedPlanSize);
        cursor = RequireCanonicalRecords(
            packet,
            cursor,
            record.AdoptedOffset,
            record.AdoptedCount,
            ScriptPacketWire.AdoptionIdentitySize,
            "prepared adoptions"
        );
        cursor = RequireCanonicalRecords(
            packet,
            cursor,
            record.RetiredOffset,
            record.RetiredCount,
            ScriptPacketWire.RetirementIdentitySize,
            "prepared retirements"
        );
        bool hasPayload = record.AdoptedCount != 0 || record.RetiredCount != 0;
        int expectedPayloadOffset = hasPayload
            ? ScriptPacketWire.Align8(ScriptPacketWire.HeaderSize + ScriptPacketWire.PreparedPlanSize)
            : 0;
        int expectedPayloadLength = hasPayload ? packet.Length - expectedPayloadOffset : 0;
        if (
            cursor != packet.Length
            || response.Header.PayloadOffset != expectedPayloadOffset
            || response.Header.PayloadLength != expectedPayloadLength
        )
        {
            throw new InvalidDataException("FETCH_PREPARED payload is not canonical.");
        }
        var adoptions = new ScriptAdoptionIdentityRecord[record.AdoptedCount];
        ulong tableOwnerId = 0;
        uint previousLocalId = 0;
        for (int index = 0; index < adoptions.Length; index++)
        {
            ScriptAdoptionIdentityRecord identity = ScriptPacketWire.ReadAdoptionIdentity(
                adoptionBytes.Slice(index * ScriptPacketWire.AdoptionIdentitySize)
            );
            if (identity.LocalId <= previousLocalId || identity.LocalId > checked((uint)nodes.Count))
            {
                throw new InvalidDataException("Prepared adoption local IDs are not a strictly ascending node subset.");
            }
            ScriptAdoptionNodeData node = nodes[checked((int)identity.LocalId - 1)];
            if (
                identity.TableOwnerId == 0
                || identity.ReferenceId == 0
                || identity.TypeId != node.ConcreteTypeId
                || identity.LayoutId != node.ExpectedLayoutId
                || tableOwnerId != 0 && identity.TableOwnerId != tableOwnerId
            )
            {
                throw new InvalidDataException(
                    $"Prepared adoption {identity.LocalId} does not match its detached node."
                );
            }
            previousLocalId = identity.LocalId;
            tableOwnerId = identity.TableOwnerId;
            adoptions[index] = identity;
        }
        var retirements = new ScriptRetirementIdentityRecord[record.RetiredCount];
        var retirementOwners = new HashSet<ScriptOwnerKey>();
        for (int index = 0; index < retirements.Length; index++)
        {
            ScriptRetirementIdentityRecord retirement = ScriptPacketWire.ReadRetirementIdentity(
                retirementBytes.Slice(index * ScriptPacketWire.RetirementIdentitySize)
            );
            var retirementOwner = new ScriptOwnerKey(
                ScriptOwnerKind.Reference,
                entityBits,
                retirement.TypeId,
                retirement.LayoutId,
                retirement.TableOwnerId,
                retirement.ReferenceId
            );
            if (
                retirement.TableOwnerId == 0
                || retirement.ReferenceId == 0
                || retirement.TypeId == 0
                || retirement.LayoutId == 0
                || !retirementOwners.Add(retirementOwner)
            )
            {
                throw new InvalidDataException("Prepared retirement identity is invalid or duplicated.");
            }
            retirements[index] = retirement;
        }
        return new PreparedPlan(adoptions, retirements);
    }

    private static void BindAndAllocate(
        ulong entityBits,
        IReadOnlyList<ScriptAdoptionNodeData> nodes,
        IReadOnlyList<ScriptAdoptionIdentityRecord> adoptions,
        List<PendingHandle> pending
    )
    {
        for (int index = 0; index < adoptions.Count; index++)
        {
            ScriptAdoptionIdentityRecord identity = adoptions[index];
            if (identity.LocalId == 0 || identity.LocalId > checked((uint)nodes.Count))
                throw new InvalidDataException("Prepared adoption local ID exceeds captured nodes.");
            ScriptAdoptionNodeData node = nodes[checked((int)identity.LocalId - 1)];
            if (
                !node.Reference.AcaciaReferenceAttachment.IsDetached
                || node.Reference.AcaciaReferenceTypeId != identity.TypeId
                || node.Reference.AcaciaReferenceLayoutId != identity.LayoutId
            )
            {
                throw new InvalidDataException(
                    "Prepared adoption reference was not detached with its exact intrinsic identity."
                );
            }
            try
            {
                node.Reference.BindAcaciaReference(
                    entityBits,
                    identity.TableOwnerId,
                    identity.ReferenceId,
                    identity.TypeId,
                    identity.LayoutId
                );
                RequireExactAdoptionReference(node.Reference, entityBits, identity);
            }
            catch (Exception bindFailure)
            {
                try
                {
                    if (node.Reference.AcaciaReferenceAttachment.IsAttached)
                        InvalidateObservedAttachment(node.Reference);
                }
                catch (Exception cleanupFailure)
                {
                    throw new AggregateException(bindFailure, cleanupFailure);
                }
                throw;
            }

            ManagedGCHandle handle = default;
            try
            {
                handle = ManagedGCHandle.Alloc(node.Reference, GCHandleType.Normal);
                ulong value = HandleValue(handle);
                if (value == 0)
                    throw new InvalidOperationException("Adoption GC handle is zero.");
                pending.Add(new PendingHandle(node, identity, handle, value));
            }
            catch (Exception allocationFailure)
            {
                var cleanupFailures = new List<Exception>();
                try
                {
                    if (node.Reference.AcaciaReferenceAttachment.IsAttached)
                        InvalidateObservedAttachment(node.Reference);
                }
                catch (Exception cleanupFailure)
                {
                    cleanupFailures.Add(cleanupFailure);
                }
                if (handle.IsAllocated)
                {
                    try
                    {
                        handle.Free();
                    }
                    catch (Exception cleanupFailure)
                    {
                        cleanupFailures.Add(cleanupFailure);
                    }
                }
                if (cleanupFailures.Count != 0)
                {
                    cleanupFailures.Insert(0, allocationFailure);
                    throw new AggregateException(cleanupFailures);
                }
                throw;
            }
        }
    }

    private static void RequireExactAdoptionReference(
        IAcaciaReferenceObject reference,
        ulong entityBits,
        ScriptAdoptionIdentityRecord identity
    )
    {
        ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
        if (
            !attachment.IsAttached
            || reference.AcaciaReferenceTypeId != identity.TypeId
            || reference.AcaciaReferenceLayoutId != identity.LayoutId
            || attachment.EntityBits != entityBits
            || attachment.TableOwnerId != identity.TableOwnerId
            || attachment.ReferenceId != identity.ReferenceId
            || attachment.TypeId != identity.TypeId
            || attachment.LayoutId != identity.LayoutId
        )
        {
            throw new InvalidDataException("Prepared adoption reference did not bind to its exact planned identity.");
        }
    }

    private static void InvalidateObservedAttachment(IAcaciaReferenceObject reference)
    {
        ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
        reference.InvalidateAcaciaReference(
            attachment.EntityBits,
            attachment.TableOwnerId,
            attachment.ReferenceId,
            attachment.TypeId,
            attachment.LayoutId
        );
    }

    private static ScriptCommitReceiptRecord ParseCommitReceipt(
        ScriptPacketResponse response,
        ScriptDigest128 plan,
        int adoptedCount,
        int retiredCount
    )
    {
        ReadOnlySpan<byte> records = response.TopRecords(ScriptPacketWire.CommitReceiptSize);
        if (
            response.Header.RecordCount != 1
            || response.Header.UsedBytes != ScriptPacketWire.HeaderSize + ScriptPacketWire.CommitReceiptSize
            || response.Header.PayloadOffset != 0
            || response.Header.PayloadLength != 0
        )
        {
            throw new InvalidDataException("COMMIT receipt is not canonical.");
        }
        ScriptCommitReceiptRecord receipt = ScriptPacketWire.ReadCommitReceipt(records);
        if (
            receipt.OwnerRevision == 0
            || receipt.FixedRevision == 0
            || receipt.GraphRevision == 0
            || receipt.AdoptedCount != adoptedCount
            || receipt.RetiredCount != retiredCount
            || (receipt.AdoptedCount != 0 || receipt.RetiredCount != 0) && receipt.TableOwnerId == 0
        )
        {
            throw new InvalidDataException("COMMIT receipt revisions/counts are invalid.");
        }
        ulong terminal = ScriptTransactionDigests.Terminal(
            plan,
            receipt.OwnerRevision,
            receipt.FixedRevision,
            receipt.GraphRevision,
            receipt.TableOwnerId,
            receipt.AdoptedCount,
            receipt.RetiredCount
        );
        if (receipt.TerminalDigest != terminal)
            throw new InvalidDataException("COMMIT terminal digest does not match its receipt.");
        return receipt;
    }

    private static int RequireCanonicalRecords(
        ReadOnlySpan<byte> packet,
        int cursor,
        uint offset,
        uint count,
        int size,
        string label
    )
    {
        if (count == 0)
        {
            if (offset != 0)
                throw new InvalidDataException($"{label} has a nonzero empty offset.");
            return cursor;
        }
        int aligned = ScriptPacketWire.Align8(cursor);
        ScriptPacketWire.RequireZeroPadding(packet, cursor, aligned, label);
        if (offset != aligned)
            throw new InvalidDataException($"{label} is not canonically aligned.");
        int end = checked(aligned + checked((int)count * size));
        if (end > packet.Length)
            throw new InvalidDataException($"{label} exceeds used bytes.");
        return end;
    }

    private static void RequireHeaderOnly(ScriptPacketResponse response, string operation)
    {
        if (
            response.Header.UsedBytes != ScriptPacketWire.HeaderSize
            || response.Header.RecordCount != 0
            || response.Header.RecordsOffset != 0
            || response.Header.PayloadOffset != 0
            || response.Header.PayloadLength != 0
        )
        {
            throw new InvalidDataException($"{operation} response is not header-only.");
        }
    }

    private static void ValidateSource(ScriptOwnerKey owner, ScriptReferenceCapturedMutation mutation)
    {
        if (mutation.EntityBits != owner.EntityBits)
            throw new InvalidOperationException("Captured mutation belongs to a different entity.");
        ulong expectedRequiredOwner = owner.Kind == ScriptOwnerKind.Reference ? owner.TableOwnerId : 0;
        if (mutation.RequiredTableOwnerId != expectedRequiredOwner)
            throw new InvalidOperationException("Captured mutation owner constraint is invalid.");
        if (
            owner.Kind == ScriptOwnerKind.Reference
            && mutation.ExternalTableOwnerId != 0
            && mutation.ExternalTableOwnerId != owner.TableOwnerId
        )
        {
            throw new InvalidOperationException("Captured mutation targets a foreign table owner.");
        }
    }

    private static ulong HandleValue(ManagedGCHandle handle) =>
        unchecked((ulong)ManagedGCHandle.ToIntPtr(handle).ToInt64());

    private static ulong NextRequestId()
    {
        ulong value = unchecked((ulong)Interlocked.Increment(ref s_requestId));
        return value == 0 ? unchecked((ulong)Interlocked.Increment(ref s_requestId)) : value;
    }

    private sealed record PreparedPlan(
        ScriptAdoptionIdentityRecord[] Adoptions,
        ScriptRetirementIdentityRecord[] Retirements
    );
}
