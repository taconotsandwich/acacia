using System.Buffers.Binary;
using System.Collections.Immutable;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Tests;

public sealed partial class ScriptReferenceTransactionPacketTests
{
    private static byte[] IntSequence(params int[] values)
    {
        byte[] payload = new byte[sizeof(int) + values.Length * sizeof(int)];
        BinaryPrimitives.WriteInt32LittleEndian(payload, values.Length);
        for (int index = 0; index < values.Length; index++)
        {
            BinaryPrimitives.WriteInt32LittleEndian(payload.AsSpan(sizeof(int) + index * sizeof(int)), values[index]);
        }
        return payload;
    }

    private static ScriptReferenceCapturedMutation Mutation(ulong entityBits, IReadOnlyList<TestReference> nodes)
    {
        var patch = new ScriptReferenceCapturedPatch(
            FieldId,
            "Edge",
            fixedOffset: -1,
            ImmutableArray.Create((byte)0x2a),
            new byte[] { 0x2b }
        );
        ImmutableArray<ScriptReferenceCapturedMutationNode> capturedNodes = nodes
            .Select(
                (node, index) =>
                    new ScriptReferenceCapturedMutationNode(
                        index + 1,
                        node,
                        node.AcaciaReferenceTypeId.Value,
                        ImmutableArray<byte>.Empty,
                        ImmutableArray<ScriptReferenceCapturedMutationField>.Empty
                    )
            )
            .ToImmutableArray();
        return new ScriptReferenceCapturedMutation(
            entityBits,
            requiredTableOwnerId: 0,
            externalTableOwnerId: 0,
            ImmutableArray.Create(patch),
            capturedNodes
        );
    }

    private sealed class TestReference : IAcaciaReferenceObject
    {
        private ReferenceAttachment _attachment;

        internal TestReference(ulong typeId, ulong layoutId)
        {
            AcaciaReferenceTypeId = new ReferenceTypeId(typeId);
            AcaciaReferenceLayoutId = new ReferenceLayoutId(layoutId);
        }

        public ReferenceTypeId AcaciaReferenceTypeId { get; }

        public ReferenceLayoutId AcaciaReferenceLayoutId { get; }

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        internal int ClearCount { get; private set; }

        internal ulong BindReferenceIdOverride { get; set; }

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) =>
            throw new NotSupportedException();

        public void ClearAcaciaReferenceScratch() => ClearCount++;

        public void BindAcaciaReference(
            Entity entity,
            ReferenceTableOwnerId tableOwnerId,
            ReferenceId referenceId,
            ReferenceTypeId typeId,
            ReferenceLayoutId layoutId
        ) =>
            _attachment = _attachment.Bind(
                entity,
                tableOwnerId,
                BindReferenceIdOverride == 0 ? referenceId : new ReferenceId(BindReferenceIdOverride),
                typeId,
                layoutId
            );

        public void InvalidateAcaciaReference(
            Entity entity,
            ReferenceTableOwnerId tableOwnerId,
            ReferenceId referenceId,
            ReferenceTypeId typeId,
            ReferenceLayoutId layoutId
        ) => _attachment = _attachment.Invalidate(entity, tableOwnerId, referenceId, typeId, layoutId);
    }

    private sealed class CollectionRoutingExchange : IScriptPacketExchange
    {
        private readonly Dictionary<uint, RoutingField> _fields = new()
        {
            [RoutingStringFieldId] = new RoutingField(DynamicString("before"), 41),
            [RoutingListFieldId] = new RoutingField(IntSequence(1, 2), 42),
            [RoutingRidFieldId] = new RoutingField(IntSequence(), 43),
        };
        private ulong _ownerRevision = 40;
        private ulong _storageEpoch = 200;

        internal Dictionary<ScriptPacketOpcode, int> OpcodeCounts { get; } = new();

        internal List<(uint FieldId, ScriptFetchFlags Flags)> Fetches { get; } = new();

        internal List<uint> PatchedFieldIds { get; } = new();

        internal byte[] FieldBytes(uint fieldId) => _fields[fieldId].Bytes.ToArray();

        public uint Exchange(Span<byte> packet)
        {
            ScriptPacketHeader request = ScriptPacketWire.ReadHeader(packet);
            OpcodeCounts[request.Opcode] = OpcodeCounts.GetValueOrDefault(request.Opcode) + 1;
            return request.Opcode switch
            {
                ScriptPacketOpcode.Fetch => WriteFetch(packet, request),
                ScriptPacketOpcode.PatchNonReference => WritePatch(packet, request),
                _ => throw new InvalidOperationException($"Unexpected collection-routing opcode {request.Opcode}."),
            };
        }

        private uint WriteFetch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(packet.Slice(ScriptPacketWire.HeaderSize));
            if (query.Owner != RoutingOwner || query.FieldCount != 1 || query.FieldIdsOffset == 0)
                throw new InvalidOperationException("Unexpected collection-routing FETCH owner.");
            uint fieldId = BinaryPrimitives.ReadUInt32LittleEndian(
                packet.Slice(checked((int)query.FieldIdsOffset), sizeof(uint))
            );
            if (!_fields.TryGetValue(fieldId, out RoutingField? field))
                throw new InvalidOperationException("Unexpected collection-routing FETCH field.");
            Fetches.Add((fieldId, query.Flags));

            int dynamicOffset = ScriptPacketWire.Align8(
                ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize
            );
            int dataOffset = ScriptPacketWire.Align8(dynamicOffset + ScriptPacketWire.DynamicFieldSize);
            int ownerNameOffset = ScriptPacketWire.Align8(dataOffset + field.Bytes.Length);
            ReadOnlySpan<byte> ownerName = "RoutingReference"u8;
            int usedBytes = ownerNameOffset + ownerName.Length;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    RoutingOwner,
                    _ownerRevision,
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
                    fieldId,
                    ScriptDynamicEncoding.Opaque,
                    ScriptDynamicFieldFlags.None,
                    field.Revision,
                    checked((uint)dataOffset),
                    checked((uint)field.Bytes.Length)
                )
            );
            field.Bytes.CopyTo(packet[dataOffset..]);
            ownerName.CopyTo(packet[ownerNameOffset..]);
            return WriteResponse(
                packet,
                request,
                usedBytes,
                ScriptPacketWire.HeaderSize,
                dynamicOffset,
                usedBytes - dynamicOffset
            );
        }

        private uint WritePatch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptPatchOwnerRecord owner = ScriptPacketWire.ReadPatchOwner(packet.Slice(ScriptPacketWire.HeaderSize));
            if (owner.Owner != RoutingOwner || owner.PatchCount != 1 || owner.ExpectedOwnerRevision != _ownerRevision)
            {
                throw new InvalidOperationException("Unexpected collection-routing PATCH owner.");
            }
            ScriptMutationPatchRecord patch = ScriptPacketWire.ReadMutationPatch(
                packet.Slice(checked((int)owner.PatchesOffset))
            );
            if (
                !_fields.TryGetValue(patch.FieldId, out RoutingField? field)
                || patch.ExpectedFieldRevision != field.Revision
                || patch.Flags != ScriptMutationPatchFlags.None
            )
            {
                throw new InvalidOperationException("Unexpected collection-routing PATCH field.");
            }

            byte[] replacement = packet
                .Slice(checked((int)patch.ValueOffset), checked((int)patch.ValueLength))
                .ToArray();
            if (!field.Bytes.AsSpan().SequenceEqual(replacement))
            {
                field = field with { Bytes = replacement, Revision = checked(field.Revision + 1) };
                _fields[patch.FieldId] = field;
                _ownerRevision = checked(_ownerRevision + 1);
                _storageEpoch = checked(_storageEpoch + 1);
            }
            PatchedFieldIds.Add(patch.FieldId);

            int resultsOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerRevisionSize;
            int usedBytes = resultsOffset + ScriptPacketWire.PatchResultSize;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerRevision(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerRevisionRecord(RoutingOwner, _ownerRevision, 31, 32, checked((uint)resultsOffset), 1)
            );
            ScriptPacketWire.WritePatchResult(
                packet.Slice(resultsOffset),
                new ScriptPatchResultRecord(patch.FieldId, field.Revision)
            );
            return WriteResponse(
                packet,
                request,
                usedBytes,
                ScriptPacketWire.HeaderSize,
                resultsOffset,
                ScriptPacketWire.PatchResultSize
            );
        }

        private uint WriteResponse(
            Span<byte> packet,
            ScriptPacketHeader request,
            int usedBytes,
            int recordsOffset,
            int payloadOffset,
            int payloadLength
        )
        {
            ScriptPacketWire.WriteHeader(
                packet,
                new ScriptPacketHeader(
                    request.Opcode,
                    ScriptPacketFlags.Response,
                    ScriptPacketStatus.Ok,
                    checked((uint)usedBytes),
                    checked((uint)usedBytes),
                    1,
                    checked((uint)recordsOffset),
                    checked((uint)payloadOffset),
                    checked((uint)payloadLength),
                    request.RequestId,
                    0,
                    _storageEpoch
                )
            );
            return (uint)ScriptPacketStatus.Ok;
        }

        private sealed record RoutingField(byte[] Bytes, ulong Revision);
    }
}
