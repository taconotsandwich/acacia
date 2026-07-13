using System.Buffers.Binary;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class ScriptImplicitWriteBatchTests : IDisposable
{
    private const uint FieldA = 1;
    private const uint FieldB = 2;

    public ScriptImplicitWriteBatchTests()
    {
        ScriptOwnerCache.DiscardImplicitWriteBatch();
        ScriptOwnerCache.EvictAll();
    }

    public void Dispose()
    {
        ScriptOwnerCache.DiscardImplicitWriteBatch();
        ScriptOwnerCache.EvictAll();
    }

    [Fact]
    public void CallbackExceptionDiscardsStagedWritesWithoutPatch()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("rollback", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x11]);
            Assert.Equal([0x11], owner.DynamicField(FieldA).Bytes);
            throw new InvalidOperationException("callback failed");
        });

        Assert.Null(fatal);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);
    }

    [Fact]
    public void SuccessfulCallbackCoalescesFieldsAndPublishesToNextCallback()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        _ = owner.DynamicField(FieldB);

        Assert.Null(ScriptBridge.GuardForDispatchPacket("write", 1, () =>
        {
            owner.WriteDynamic(FieldB, [0x21]);
            owner.WriteDynamic(FieldA, [0x11]);
            owner.WriteDynamic(FieldA, [0x12]);
            Assert.Equal([0x12], owner.DynamicField(FieldA).Bytes);
        }));

        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([FieldA, FieldB], exchange.PatchedFieldIds.Single());
        Assert.Null(ScriptBridge.GuardForDispatchPacket("read", 1, () =>
        {
            Assert.Equal([0x12], owner.DynamicField(FieldA).Bytes);
            Assert.Equal([0x21], owner.DynamicField(FieldB).Bytes);
        }));
        Assert.Equal(1, exchange.PatchCount);
    }

    [Fact]
    public void UncachedReadFetchesBeforeCallbackCommit()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();

        Assert.Null(ScriptBridge.GuardForDispatchPacket("early-read", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x13]);
            Assert.Equal([0x20], owner.DynamicField(FieldB).Bytes);
        }));

        Assert.Equal(["FETCH:2", "PATCH:1"], exchange.Operations);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([0x13], owner.DynamicField(FieldA).Bytes);
    }

    [Fact]
    public void UncachedReadThenExceptionRollsBackWithoutPatch()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();

        Assert.Null(ScriptBridge.GuardForDispatchPacket("early-read-rollback", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x13]);
            Assert.Equal([0x20], owner.DynamicField(FieldB).Bytes);
            throw new InvalidOperationException("callback failed after fetch");
        }));

        Assert.Equal(["FETCH:2"], exchange.Operations);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);
    }

    [Fact]
    public void ExplicitBatchThenExceptionRollsBackAllPendingWritesWithoutPatch()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        _ = owner.DynamicField(FieldB);
        exchange.Operations.Clear();

        Assert.Null(ScriptBridge.GuardForDispatchPacket("explicit-batch-rollback", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x15]);
            owner.WriteBatch(
                [new ScriptBatchFieldWrite(FieldB, -1, new byte[] { 0x25 })]);
            Assert.Equal([0x15], owner.DynamicField(FieldA).Bytes);
            Assert.Equal([0x25], owner.DynamicField(FieldB).Bytes);
            throw new InvalidOperationException("callback failed after explicit batch");
        }));

        Assert.Empty(exchange.Operations);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);
        Assert.Equal([0x20], owner.DynamicField(FieldB).Bytes);
    }

    [Fact]
    public void NoWriteCallbackDoesNotAllocateImplicitBatchState()
    {
        Assert.False(ScriptOwnerCache.ImplicitWriteBatchAllocatedForTests);

        Assert.Null(ScriptBridge.GuardForDispatchPacket("no-write", 1, static () =>
        {
            Assert.False(ScriptOwnerCache.ImplicitWriteBatchAllocatedForTests);
        }));

        Assert.False(ScriptOwnerCache.ImplicitWriteBatchAllocatedForTests);
    }

    [Fact]
    public void PreviouslyResolvedFieldRejectsPendingResolutionAndRollsBack()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicReferenceField(FieldA);
        exchange.Operations.Clear();

        Assert.Null(ScriptBridge.GuardForDispatchPacket("pending-resolve", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            _ = owner.DynamicReferenceField(FieldA);
        }));

        Assert.Empty(exchange.Operations);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);
    }

    [Fact]
    public void RevisionConflictIsFatalAndDoesNotPublishPendingBytes()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        exchange.RejectNextPatch = true;

        ScriptPacketException fatal = Assert.IsType<ScriptPacketException>(
            ScriptBridge.GuardForDispatchPacket("conflict", 1, () =>
                owner.WriteDynamic(FieldA, [0x14])));

        Assert.Equal(ScriptPacketStatus.RevisionConflict, fatal.Status);
        Assert.True(fatal.Fatal);
        Assert.Throws<InvalidOperationException>(() => owner.DynamicField(FieldA));
        ScriptOwnerCache refreshed = ScriptOwnerCache.For(
            ImplicitBatchExchange.Owner,
            new ScriptPacketTransport(exchange));
        Assert.Equal([0x10], refreshed.DynamicField(FieldA).Bytes);
    }

    private static (ScriptOwnerCache Owner, ImplicitBatchExchange Exchange) CreateOwner()
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange);
        return (ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport), exchange);
    }

    private sealed class ImplicitBatchExchange : IScriptPacketExchange
    {
        internal static readonly ScriptOwnerKey Owner =
            ScriptOwnerKey.ForScript(0xc01, 0xc02, 0xc03);

        private readonly Dictionary<uint, FieldState> _fields = new()
        {
            [FieldA] = new FieldState([0x10], 10),
            [FieldB] = new FieldState([0x20], 20),
        };
        private ulong _ownerRevision = 30;
        private ulong _storageEpoch = 40;

        internal bool RejectNextPatch { get; set; }

        internal int PatchCount { get; private set; }

        internal List<uint[]> PatchedFieldIds { get; } = new();

        internal List<string> Operations { get; } = new();

        public uint Exchange(Span<byte> packet)
        {
            ScriptPacketHeader request = ScriptPacketWire.ReadHeader(packet);
            return request.Opcode switch
            {
                ScriptPacketOpcode.Fetch => WriteFetch(packet, request),
                ScriptPacketOpcode.PatchNonReference => WritePatch(packet, request),
                _ => throw new InvalidOperationException($"Unexpected opcode {request.Opcode}."),
            };
        }

        private uint WriteFetch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (query.Owner != Owner || query.FieldCount == 0)
                throw new InvalidOperationException("Unexpected implicit-batch FETCH request.");
            var fieldIds = new uint[query.FieldCount];
            for (int index = 0; index < fieldIds.Length; index++)
            {
                fieldIds[index] = BinaryPrimitives.ReadUInt32LittleEndian(
                    packet.Slice(checked((int)query.FieldIdsOffset) + index * sizeof(uint)));
            }
            Operations.Add($"FETCH:{string.Join(',', fieldIds)}");

            int dynamicOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize;
            int dataCursor = ScriptPacketWire.Align8(
                dynamicOffset + fieldIds.Length * ScriptPacketWire.DynamicFieldSize);
            var dataOffsets = new int[fieldIds.Length];
            for (int index = 0; index < fieldIds.Length; index++)
            {
                dataOffsets[index] = dataCursor;
                dataCursor = ScriptPacketWire.Align8(dataCursor + _fields[fieldIds[index]].Bytes.Length);
            }
            int nameOffset = dataCursor;
            ReadOnlySpan<byte> name = "ImplicitBatch"u8;
            int usedBytes = nameOffset + name.Length;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    Owner,
                    _ownerRevision,
                    31,
                    32,
                    0,
                    0,
                    checked((uint)dynamicOffset),
                    checked((uint)fieldIds.Length),
                    0,
                    0,
                    checked((uint)nameOffset),
                    checked((uint)name.Length)));
            for (int index = 0; index < fieldIds.Length; index++)
            {
                uint fieldId = fieldIds[index];
                FieldState field = _fields[fieldId];
                ScriptPacketWire.WriteDynamicField(
                    packet.Slice(dynamicOffset + index * ScriptPacketWire.DynamicFieldSize),
                    new ScriptDynamicFieldRecord(
                        fieldId,
                        ScriptDynamicEncoding.Opaque,
                        ScriptDynamicFieldFlags.None,
                        field.Revision,
                        checked((uint)dataOffsets[index]),
                        checked((uint)field.Bytes.Length)));
                field.Bytes.CopyTo(packet[dataOffsets[index]..]);
            }
            name.CopyTo(packet[nameOffset..]);
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                ScriptPacketFlags.Response,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                dynamicOffset,
                usedBytes - dynamicOffset);
        }

        private uint WritePatch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptPatchOwnerRecord owner = ScriptPacketWire.ReadPatchOwner(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (owner.Owner != Owner || owner.ExpectedOwnerRevision != _ownerRevision)
                throw new InvalidOperationException("Unexpected implicit-batch PATCH owner.");
            PatchCount++;
            if (RejectNextPatch)
            {
                RejectNextPatch = false;
                return WriteFailure(packet, request, "injected revision conflict"u8);
            }

            var mutations = new ScriptMutationPatchRecord[owner.PatchCount];
            var fieldIds = new uint[owner.PatchCount];
            bool changed = false;
            for (int index = 0; index < mutations.Length; index++)
            {
                ScriptMutationPatchRecord mutation = ScriptPacketWire.ReadMutationPatch(
                    packet.Slice(
                        checked((int)owner.PatchesOffset) +
                        index * ScriptPacketWire.MutationPatchSize));
                FieldState field = _fields[mutation.FieldId];
                if (mutation.ExpectedFieldRevision != field.Revision)
                    throw new InvalidOperationException("Unexpected implicit-batch field revision.");
                byte[] value = packet.Slice(
                    checked((int)mutation.ValueOffset),
                    checked((int)mutation.ValueLength)).ToArray();
                if (!field.Bytes.AsSpan().SequenceEqual(value))
                {
                    field = new FieldState(value, field.Revision + 1);
                    _fields[mutation.FieldId] = field;
                    changed = true;
                }
                mutations[index] = mutation;
                fieldIds[index] = mutation.FieldId;
            }
            PatchedFieldIds.Add(fieldIds);
            Operations.Add($"PATCH:{string.Join(',', fieldIds)}");
            if (changed)
            {
                _ownerRevision++;
                _storageEpoch++;
            }

            int resultsOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerRevisionSize;
            int usedBytes = resultsOffset + mutations.Length * ScriptPacketWire.PatchResultSize;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerRevision(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerRevisionRecord(
                    Owner,
                    _ownerRevision,
                    31,
                    32,
                    checked((uint)resultsOffset),
                    checked((uint)mutations.Length)));
            for (int index = 0; index < mutations.Length; index++)
            {
                ScriptPacketWire.WritePatchResult(
                    packet.Slice(resultsOffset + index * ScriptPacketWire.PatchResultSize),
                    new ScriptPatchResultRecord(
                        mutations[index].FieldId,
                        _fields[mutations[index].FieldId].Revision));
            }
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                ScriptPacketFlags.Response,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                resultsOffset,
                usedBytes - resultsOffset);
        }

        private uint WriteFailure(
            Span<byte> packet,
            ScriptPacketHeader request,
            ReadOnlySpan<byte> detail)
        {
            int usedBytes = ScriptPacketWire.HeaderSize + detail.Length;
            packet[..usedBytes].Clear();
            detail.CopyTo(packet[ScriptPacketWire.HeaderSize..]);
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.RevisionConflict,
                ScriptPacketFlags.Response | ScriptPacketFlags.Fatal,
                usedBytes,
                0,
                0,
                ScriptPacketWire.HeaderSize,
                detail.Length);
        }

        private uint WriteHeader(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptPacketStatus status,
            ScriptPacketFlags flags,
            int usedBytes,
            int recordCount,
            int recordsOffset,
            int payloadOffset,
            int payloadLength)
        {
            ScriptPacketWire.WriteHeader(
                packet,
                new ScriptPacketHeader(
                    request.Opcode,
                    flags,
                    status,
                    checked((uint)usedBytes),
                    checked((uint)usedBytes),
                    checked((uint)recordCount),
                    checked((uint)recordsOffset),
                    checked((uint)payloadOffset),
                    checked((uint)payloadLength),
                    request.RequestId,
                    request.TransactionId,
                    _storageEpoch));
            return (uint)status;
        }

        private sealed record FieldState(byte[] Bytes, ulong Revision);
    }
}
