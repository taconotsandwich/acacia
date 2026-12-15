using System.Collections.Immutable;

namespace Acacia.Engine.Tests;

public sealed partial class ScriptReferenceTransactionPacketTests
{
    private sealed class TransactionExchange : IScriptPacketExchange
    {
        internal const ulong TableOwnerId = 0x500;
        private const ulong TransactionId = 0x600;
        private const ulong DigestLow = 0x700;
        private const ulong DigestHigh = 0x701;
        private readonly uint[] _adoptedLocalIds;
        private byte[] _boundaryBytes = [0x30];
        private ulong _boundaryOwnerRevision = 30;
        private ulong _boundaryFieldRevision = 40;
        private ulong _boundaryStorageEpoch = 100;

        internal TransactionExchange(uint[] adoptedLocalIds)
        {
            _adoptedLocalIds = adoptedLocalIds;
            FetchPreparedBytes = checked(
                ScriptPacketWire.HeaderSize
                + ScriptPacketWire.PreparedPlanSize
                + adoptedLocalIds.Length * ScriptPacketWire.AdoptionIdentitySize
            );
        }

        internal Dictionary<ScriptPacketOpcode, int> OpcodeCounts { get; } = new();

        internal ScriptPacketOpcode? ThrowOnOpcode { get; init; }

        internal ScriptPacketStatus CommitStatus { get; init; } = ScriptPacketStatus.Ok;

        internal ScriptPacketStatus PrepareStatus { get; init; } = ScriptPacketStatus.Ok;

        internal ScriptPacketStatus FetchPreparedStatus { get; init; } = ScriptPacketStatus.Ok;

        internal bool MalformedCommitReceipt { get; init; }

        internal bool MalformedPrepareReceipt { get; init; }

        internal bool MalformedPreparedPlan { get; init; }

        internal ScriptPrepareReceiptFlags PrepareFlags { get; init; }

        internal bool ZeroCommitTableOwner { get; init; }

        internal bool RejectNextBoundaryPatch { get; set; }

        internal ulong FetchEpoch { get; init; } = 100;

        internal ulong PrepareEpoch { get; init; } = 100;

        internal ulong FetchPreparedEpoch { get; init; } = 100;

        internal ulong CommitEpoch { get; init; } = 100;

        internal ulong AbortEpoch { get; init; } = 100;

        internal ScriptPacketFlags PrepareHeaderFlags { get; init; }

        internal int FetchPreparedBytes { get; }

        internal int FetchPreparedCapacity { get; private set; }

        internal uint CommitHandleCount { get; private set; }

        internal int BoundaryPatchCount { get; private set; }

        public uint Exchange(Span<byte> packet)
        {
            ScriptPacketHeader request = ScriptPacketWire.ReadHeader(packet);
            OpcodeCounts[request.Opcode] = OpcodeCounts.GetValueOrDefault(request.Opcode) + 1;
            if (ThrowOnOpcode == request.Opcode)
                throw new InvalidOperationException($"injected {request.Opcode} transport trap");
            return request.Opcode switch
            {
                ScriptPacketOpcode.Fetch => IsBoundaryFetch(packet)
                    ? WriteBoundaryFetch(packet, request)
                    : WriteFetch(packet, request),
                ScriptPacketOpcode.PatchNonReference => WriteBoundaryPatch(packet, request),
                ScriptPacketOpcode.Prepare => WritePrepare(packet, request),
                ScriptPacketOpcode.FetchPrepared => WritePrepared(packet, request),
                ScriptPacketOpcode.Commit => WriteCommit(packet, request),
                ScriptPacketOpcode.Abort => WriteHeaderOnly(packet, request, ScriptPacketStatus.Ok, TransactionId),
                _ => throw new InvalidOperationException($"Unexpected opcode {request.Opcode}."),
            };
        }

        private static bool IsBoundaryFetch(ReadOnlySpan<byte> packet)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(packet.Slice(ScriptPacketWire.HeaderSize));
            return query.Owner == BoundaryOwner;
        }

        private uint WriteBoundaryFetch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(packet.Slice(ScriptPacketWire.HeaderSize));
            if (query.Owner != BoundaryOwner || query.FieldCount != 1)
                throw new InvalidOperationException("Unexpected boundary FETCH request.");
            uint fieldId = System.Buffers.Binary.BinaryPrimitives.ReadUInt32LittleEndian(
                packet.Slice(checked((int)query.FieldIdsOffset), sizeof(uint))
            );
            if (fieldId != BoundaryFieldId)
                throw new InvalidOperationException("Unexpected boundary FETCH field.");

            int dynamicOffset = ScriptPacketWire.Align8(
                ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize
            );
            int dataOffset = ScriptPacketWire.Align8(dynamicOffset + ScriptPacketWire.DynamicFieldSize);
            int ownerNameOffset = ScriptPacketWire.Align8(dataOffset + _boundaryBytes.Length);
            ReadOnlySpan<byte> ownerName = "BoundaryOwner"u8;
            int usedBytes = ownerNameOffset + ownerName.Length;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    BoundaryOwner,
                    _boundaryOwnerRevision,
                    31,
                    32,
                    0,
                    0,
                    checked((uint)dynamicOffset),
                    1,
                    0,
                    0,
                    checked((uint)ownerNameOffset),
                    checked((uint)ownerName.Length)
                )
            );
            ScriptPacketWire.WriteDynamicField(
                packet.Slice(dynamicOffset),
                new ScriptDynamicFieldRecord(
                    BoundaryFieldId,
                    ScriptDynamicEncoding.Opaque,
                    ScriptDynamicFieldFlags.None,
                    _boundaryFieldRevision,
                    checked((uint)dataOffset),
                    checked((uint)_boundaryBytes.Length)
                )
            );
            _boundaryBytes.CopyTo(packet[dataOffset..]);
            ownerName.CopyTo(packet[ownerNameOffset..]);
            return WriteResponseHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                dynamicOffset,
                usedBytes - dynamicOffset,
                transactionId: 0,
                storageEpoch: _boundaryStorageEpoch
            );
        }

        private uint WriteBoundaryPatch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptPatchOwnerRecord owner = ScriptPacketWire.ReadPatchOwner(packet.Slice(ScriptPacketWire.HeaderSize));
            if (
                owner.Owner != BoundaryOwner
                || owner.PatchCount != 1
                || owner.ExpectedOwnerRevision != _boundaryOwnerRevision
            )
            {
                throw new InvalidOperationException("Unexpected boundary PATCH owner.");
            }
            ScriptMutationPatchRecord mutation = ScriptPacketWire.ReadMutationPatch(
                packet.Slice(checked((int)owner.PatchesOffset))
            );
            if (
                mutation.FieldId != BoundaryFieldId
                || mutation.ExpectedFieldRevision != _boundaryFieldRevision
                || mutation.Flags != ScriptMutationPatchFlags.None
            )
            {
                throw new InvalidOperationException("Unexpected boundary PATCH field.");
            }

            BoundaryPatchCount++;
            if (RejectNextBoundaryPatch)
            {
                RejectNextBoundaryPatch = false;
                return WriteHeaderOnly(packet, request, ScriptPacketStatus.RevisionConflict, transactionId: 0);
            }

            byte[] value = packet
                .Slice(checked((int)mutation.ValueOffset), checked((int)mutation.ValueLength))
                .ToArray();
            bool changed = !_boundaryBytes.AsSpan().SequenceEqual(value);
            if (changed)
            {
                _boundaryBytes = value;
                _boundaryFieldRevision++;
                _boundaryOwnerRevision++;
                _boundaryStorageEpoch++;
            }

            int resultsOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerRevisionSize;
            int usedBytes = resultsOffset + ScriptPacketWire.PatchResultSize;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerRevision(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerRevisionRecord(
                    BoundaryOwner,
                    _boundaryOwnerRevision,
                    31,
                    32,
                    checked((uint)resultsOffset),
                    1
                )
            );
            ScriptPacketWire.WritePatchResult(
                packet.Slice(resultsOffset),
                new ScriptPatchResultRecord(BoundaryFieldId, _boundaryFieldRevision)
            );
            return WriteResponseHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                resultsOffset,
                usedBytes - resultsOffset,
                transactionId: 0,
                storageEpoch: _boundaryStorageEpoch
            );
        }

        private uint WriteFetch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(packet.Slice(ScriptPacketWire.HeaderSize));
            const int dynamicOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize;
            const int dataOffset = dynamicOffset + ScriptPacketWire.DynamicFieldSize;
            const int ownerNameOffset = 200;
            ReadOnlySpan<byte> ownerName = "Owner"u8;
            int usedBytes = ownerNameOffset + ownerName.Length;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    query.Owner,
                    10,
                    11,
                    12,
                    0,
                    0,
                    dynamicOffset,
                    1,
                    0,
                    0,
                    ownerNameOffset,
                    checked((uint)ownerName.Length)
                )
            );
            ScriptPacketWire.WriteDynamicField(
                packet.Slice(dynamicOffset),
                new ScriptDynamicFieldRecord(
                    FieldId,
                    ScriptDynamicEncoding.Opaque,
                    ScriptDynamicFieldFlags.None,
                    13,
                    dataOffset,
                    1
                )
            );
            packet[dataOffset] = 0x2a;
            ownerName.CopyTo(packet[ownerNameOffset..]);
            return WriteResponseHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                usedBytes,
                recordCount: 1,
                recordsOffset: ScriptPacketWire.HeaderSize,
                payloadOffset: dynamicOffset,
                payloadLength: usedBytes - dynamicOffset,
                transactionId: 0
            );
        }

        private uint WritePrepare(Span<byte> packet, ScriptPacketHeader request)
        {
            if (PrepareStatus != ScriptPacketStatus.Ok)
                return WriteHeaderOnly(packet, request, PrepareStatus, transactionId: 0);
            const int usedBytes = ScriptPacketWire.HeaderSize + ScriptPacketWire.PrepareReceiptSize;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WritePrepareReceipt(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptPrepareReceiptRecord(
                    MalformedPrepareReceipt ? 0 : DigestLow,
                    MalformedPrepareReceipt ? 0 : DigestHigh,
                    checked((uint)FetchPreparedBytes),
                    checked((uint)_adoptedLocalIds.Length),
                    0,
                    PrepareFlags,
                    1,
                    11
                )
            );
            return WriteResponseHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                0,
                0,
                TransactionId
            );
        }

        private uint WritePrepared(Span<byte> packet, ScriptPacketHeader request)
        {
            if (FetchPreparedStatus != ScriptPacketStatus.Ok)
                return WriteHeaderOnly(packet, request, FetchPreparedStatus, TransactionId);
            FetchPreparedCapacity = packet.Length;
            packet[..FetchPreparedBytes].Clear();
            uint adoptionOffset =
                _adoptedLocalIds.Length == 0
                    ? 0
                    : checked((uint)(ScriptPacketWire.HeaderSize + ScriptPacketWire.PreparedPlanSize));
            ScriptPacketWire.WritePreparedPlan(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptPreparedPlanRecord(
                    MalformedPreparedPlan ? DigestLow ^ 1 : DigestLow,
                    DigestHigh,
                    adoptionOffset,
                    checked((uint)_adoptedLocalIds.Length),
                    0,
                    0
                )
            );
            for (int index = 0; index < _adoptedLocalIds.Length; index++)
            {
                uint localId = _adoptedLocalIds[index];
                ScriptPacketWire.WriteAdoptionIdentity(
                    packet.Slice(checked((int)adoptionOffset) + index * ScriptPacketWire.AdoptionIdentitySize),
                    new ScriptAdoptionIdentityRecord(
                        localId,
                        TableOwnerId,
                        checked(0x800UL + localId),
                        checked(0x2ffUL + localId),
                        checked(0x3ffUL + localId)
                    )
                );
            }
            int payloadOffset = _adoptedLocalIds.Length == 0 ? 0 : checked((int)adoptionOffset);
            int payloadLength = _adoptedLocalIds.Length == 0 ? 0 : FetchPreparedBytes - payloadOffset;
            return WriteResponseHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                FetchPreparedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                payloadOffset,
                payloadLength,
                TransactionId
            );
        }

        private uint WriteCommit(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptCommitBodyRecord body = ScriptPacketWire.ReadCommitBody(packet.Slice(ScriptPacketWire.HeaderSize));
            CommitHandleCount = body.HandleCount;
            if (CommitStatus != ScriptPacketStatus.Ok)
                return WriteHeaderOnly(packet, request, CommitStatus, TransactionId);
            _boundaryStorageEpoch = CommitEpoch;
            const int usedBytes = ScriptPacketWire.HeaderSize + ScriptPacketWire.CommitReceiptSize;
            packet[..usedBytes].Clear();
            ulong tableOwnerId = _adoptedLocalIds.Length == 0 || ZeroCommitTableOwner ? 0 : TableOwnerId;
            ulong terminal = ScriptTransactionDigests.Terminal(
                new ScriptDigest128(DigestLow, DigestHigh),
                20,
                21,
                22,
                tableOwnerId,
                checked((uint)_adoptedLocalIds.Length),
                0
            );
            if (MalformedCommitReceipt)
                terminal ^= 1;
            ScriptPacketWire.WriteCommitReceipt(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptCommitReceiptRecord(
                    20,
                    21,
                    22,
                    tableOwnerId,
                    checked((uint)_adoptedLocalIds.Length),
                    0,
                    terminal
                )
            );
            return WriteResponseHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                0,
                0,
                TransactionId
            );
        }

        private uint WriteHeaderOnly(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptPacketStatus status,
            ulong transactionId
        )
        {
            ReadOnlySpan<byte> detail = status == ScriptPacketStatus.Ok ? [] : "error"u8;
            int usedBytes = ScriptPacketWire.HeaderSize + detail.Length;
            packet[..usedBytes].Clear();
            detail.CopyTo(packet[ScriptPacketWire.HeaderSize..]);
            return WriteResponseHeader(
                packet,
                request,
                status,
                usedBytes,
                0,
                0,
                detail.IsEmpty ? 0 : ScriptPacketWire.HeaderSize,
                detail.Length,
                transactionId
            );
        }

        private uint WriteResponseHeader(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptPacketStatus status,
            int usedBytes,
            int recordCount,
            int recordsOffset,
            int payloadOffset,
            int payloadLength,
            ulong transactionId,
            ulong? storageEpoch = null
        )
        {
            bool fatal =
                status
                is ScriptPacketStatus.RevisionConflict
                    or ScriptPacketStatus.AccessViolation
                    or ScriptPacketStatus.Internal
                    or ScriptPacketStatus.FatalManaged;
            ScriptPacketWire.WriteHeader(
                packet,
                new ScriptPacketHeader(
                    request.Opcode,
                    ScriptPacketFlags.Response
                        | (fatal ? ScriptPacketFlags.Fatal : ScriptPacketFlags.None)
                        | (request.Opcode == ScriptPacketOpcode.Prepare ? PrepareHeaderFlags : ScriptPacketFlags.None),
                    status,
                    checked((uint)usedBytes),
                    checked((uint)usedBytes),
                    checked((uint)recordCount),
                    checked((uint)recordsOffset),
                    checked((uint)payloadOffset),
                    checked((uint)payloadLength),
                    request.RequestId,
                    transactionId,
                    storageEpoch
                        ?? (
                            request.Opcode switch
                            {
                                ScriptPacketOpcode.Fetch => FetchEpoch,
                                ScriptPacketOpcode.Prepare => PrepareEpoch,
                                ScriptPacketOpcode.FetchPrepared => FetchPreparedEpoch,
                                ScriptPacketOpcode.Commit => CommitEpoch,
                                ScriptPacketOpcode.Abort => AbortEpoch,
                                ScriptPacketOpcode.PatchNonReference => _boundaryStorageEpoch,
                                _ => 100,
                            }
                        )
                )
            );
            return (uint)status;
        }
    }
}
