using Acacia.Engine;
using System.Reflection;
using Acacia.Engine.Serialization;
using Xunit;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tests;
public sealed partial class ScriptOwnerCacheEpochTests {

    [Fact]
    public void WrongTypeDestroyHandleIsFatalButStillReleasesHandleAndEvictsEntityCaches()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache cache = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        Assert.Equal([0xb0], cache.DynamicField(FieldId).Bytes);
        var target = new object();
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(target);
        ulong handleBits = unchecked((ulong)RuntimeGCHandle.ToIntPtr(handle).ToInt64());
        bool released = false;
        ulong releasedHandle = 0;
        try
        {
            PlayModeRuntime.FreeGCHandleForTests = candidateHandle =>
            {
                releasedHandle = candidateHandle;
                handle.Free();
                released = true;
            };
            PlayModeRuntime.TrackGCHandle(handleBits);
            Assert.Throws<ScriptDispatchFatalException>(() =>
                ScriptBridge.InvokeDestroy(handleBits, EpochExchange.OwnerB.EntityBits));
            ScriptBridge.InvokeEntityDestroyed(EpochExchange.OwnerB.EntityBits);

            Assert.Throws<InvalidOperationException>(() => cache.DynamicField(FieldId));
            Assert.True(released);
            Assert.Equal(handleBits, releasedHandle);
            Assert.Null(AcaciaScript.Current);
        }
        finally
        {
            PlayModeRuntime.FreeGCHandleForTests = null;
            if (!released)
                handle.Free();
            ScriptOwnerCache.EvictAll();
        }
    }

    [Fact]
    public void EvictEntityInvalidatesEveryIndexedOwnerAndKeepsOtherEntities()
    {
        const ulong targetEntity = 0x0000000100000e01;
        const ulong survivingEntity = 0x0000000100000e02;
        var targetCaches = new ScriptOwnerCache[256];
        for (int index = 0; index < targetCaches.Length; index++)
        {
            targetCaches[index] = ScriptOwnerCache.For(
                ScriptOwnerKey.ForScript(
                    targetEntity,
                    checked((ulong)index + 1),
                    1,
                    1));
        }
        ScriptOwnerKey survivingOwner = ScriptOwnerKey.ForScript(survivingEntity, 1, 1, 1);
        ScriptOwnerCache survivor = ScriptOwnerCache.For(survivingOwner);

        ScriptOwnerCache.EvictEntity(targetEntity);

        for (int index = 0; index < targetCaches.Length; index++)
        {
            ScriptOwnerKey owner = ScriptOwnerKey.ForScript(
                targetEntity,
                checked((ulong)index + 1),
                1,
                1);
            Assert.False(targetCaches[index].IsReusableFor(owner));
            Assert.NotSame(targetCaches[index], ScriptOwnerCache.For(owner));
        }
        Assert.True(survivor.IsReusableFor(survivingOwner));
        Assert.Same(survivor, ScriptOwnerCache.For(survivingOwner));
    }

    [Fact]
    public void ReplacementAttachmentUsesADistinctOwnerCache()
    {
        ScriptOwnerKey original = ScriptOwnerKey.ForScript(0xe10, 0xe11, 0xe12, 0xe13);
        ScriptOwnerKey replacement = ScriptOwnerKey.ForScript(0xe10, 0xe11, 0xe12, 0xe14);
        ScriptOwnerCache originalCache = ScriptOwnerCache.For(original);

        Assert.False(originalCache.IsReusableFor(replacement));
        Assert.NotSame(originalCache, ScriptOwnerCache.For(replacement));
    }

    private static void AssertAmbiguousCommittedPatch(EpochExchange exchange)
    {
        ScriptOwnerCache.EvictAll();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache ownerA = ScriptOwnerCache.For(EpochExchange.OwnerA, transport);
        ScriptOwnerCache ownerB = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        Assert.Equal([0xa0], ownerA.DynamicField(FieldId).Bytes);
        Assert.Equal([0xb0], ownerB.DynamicField(FieldId).Bytes);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ownerA.WriteBatch([
                new ScriptBatchFieldWrite(FieldId, FixedOffset: -1, new byte[] { 0xa1 }),
            ]));

        Assert.Throws<InvalidOperationException>(() => ownerA.DynamicField(FieldId));
        Assert.Throws<InvalidOperationException>(() => ownerB.DynamicField(FieldId));
        ScriptOwnerCache refreshedA = ScriptOwnerCache.For(EpochExchange.OwnerA, transport);
        Assert.Equal([0xa1], refreshedA.DynamicField(FieldId).Bytes);
    }

    private sealed class EpochExchange : IScriptPacketExchange
    {
        internal static readonly ScriptOwnerKey OwnerA =
            ScriptOwnerKey.ForScript(0xa01, 0xa02, 0xa03, 0xa04);
        internal static readonly ScriptOwnerKey OwnerB =
            ScriptOwnerKey.ForScript(0xb01, 0xb02, 0xb03, 0xb04);

        private ulong _epoch = 10;
        private byte _ownerAValue = 0xa0;
        private ulong _ownerARevision = 10;
        private ulong _ownerAFieldRevision = 13;
        private byte _ownerBValue = 0xb0;
        private ulong _ownerBRevision = 20;
        private ulong _ownerBFieldRevision = 23;

        internal List<ulong> OwnerAKnownRevisions { get; } = new();

        internal ulong Epoch => _epoch;

        internal bool AdvanceEpochOnPatch { get; init; }

        internal bool ChangedPatchResponse { get; init; }

        internal bool ThrowAfterPatchCommit { get; init; }

        internal bool MalformAfterPatchCommit { get; init; }

        internal bool ThrowOnNextFetch { get; set; }

        internal bool ReturnMismatchedSameEpochFetch { get; set; }

        internal bool ReturnFullSameEpochFetch { get; set; }

        internal bool CommitChangedPatch { get; init; }

        internal bool ReturnUnchangedForReferenceFetch { get; init; }

        internal void MutateOwnerB()
        {
            _epoch = 11;
            _ownerBValue = 0xb1;
            _ownerBRevision = 21;
            _ownerBFieldRevision = 24;
        }

        internal void BeginNetworkMutation()
        {
            _epoch++;
        }

        internal void CommitOwnerBWithPostcommitEpoch()
        {
            _ownerBValue = 0xb1;
            _ownerBRevision++;
            _ownerBFieldRevision++;
            _epoch++;
        }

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
            if (ThrowOnNextFetch)
            {
                ThrowOnNextFetch = false;
                throw new InvalidOperationException("injected FETCH trap");
            }
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (ReturnUnchangedForReferenceFetch &&
                (query.Flags & ScriptFetchFlags.ResolveReferences) != 0)
            {
                packet[..ScriptPacketWire.HeaderSize].Clear();
                return WriteHeader(
                    packet,
                    request,
                    ScriptPacketFlags.Response | ScriptPacketFlags.Unchanged,
                    ScriptPacketWire.HeaderSize,
                    0,
                    0,
                    0,
                    0);
            }
            if (query.Owner == OwnerA)
                OwnerAKnownRevisions.Add(query.KnownOwnerRevision);
            ulong ownerRevision = query.Owner == OwnerA ? _ownerARevision : _ownerBRevision;
            bool forceOwnerAFullResponse = query.Owner == OwnerA &&
                (ReturnMismatchedSameEpochFetch || ReturnFullSameEpochFetch);
            if (query.KnownOwnerRevision == ownerRevision && !forceOwnerAFullResponse)
            {
                packet[..ScriptPacketWire.HeaderSize].Clear();
                return WriteHeader(
                    packet,
                    request,
                    ScriptPacketFlags.Response | ScriptPacketFlags.Unchanged,
                    ScriptPacketWire.HeaderSize,
                    0,
                    0,
                    0,
                    0);
            }

            const int dynamicOffset = ScriptPacketWire.HeaderSize +
                ScriptPacketWire.OwnerSnapshotSize;
            const int dataOffset = dynamicOffset + ScriptPacketWire.DynamicFieldSize;
            const int nameOffset = 200;
            int usedBytes = nameOffset + 1;
            byte value = query.Owner == OwnerA ? _ownerAValue : _ownerBValue;
            ulong fieldRevision = query.Owner == OwnerA
                ? _ownerAFieldRevision
                : _ownerBFieldRevision;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    query.Owner,
                    ReturnMismatchedSameEpochFetch && query.Owner == OwnerA
                        ? ownerRevision + 1
                        : ownerRevision,
                    query.Owner == OwnerA ? 11UL : 21UL,
                    query.Owner == OwnerA ? 12UL : 22UL,
                    0,
                    0,
                    dynamicOffset,
                    1,
                    0,
                    0,
                    nameOffset,
                    1));
            ScriptPacketWire.WriteDynamicField(
                packet.Slice(dynamicOffset),
                new ScriptDynamicFieldRecord(
                    FieldId,
                    ScriptDynamicEncoding.Opaque,
                    ScriptDynamicFieldFlags.None,
                    fieldRevision,
                    dataOffset,
                    1));
            packet[dataOffset] = value;
            packet[nameOffset] = query.Owner == OwnerA ? (byte)'A' : (byte)'B';
            return WriteHeader(
                packet,
                request,
                ScriptPacketFlags.Response,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                dynamicOffset,
                usedBytes - dynamicOffset);
        }

        private uint WritePatch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptPatchOwnerRecord patch = ScriptPacketWire.ReadPatchOwner(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (patch.Owner != OwnerA ||
                patch.ExpectedOwnerRevision != _ownerARevision || patch.PatchCount != 1)
                throw new InvalidOperationException("Unexpected owner A patch request.");
            ScriptMutationPatchRecord mutation = ScriptPacketWire.ReadMutationPatch(
                packet.Slice(checked((int)patch.PatchesOffset)));
            byte replacement = packet[checked((int)mutation.ValueOffset)];
            if (CommitChangedPatch && replacement != _ownerAValue)
            {
                _ownerAValue = replacement;
                _ownerARevision++;
                _ownerAFieldRevision++;
                _epoch++;
            }
            if (ThrowAfterPatchCommit || MalformAfterPatchCommit)
            {
                if (replacement != _ownerAValue)
                {
                    _ownerAValue = replacement;
                    _ownerARevision++;
                    _ownerAFieldRevision++;
                    _epoch++;
                }
                if (ThrowAfterPatchCommit)
                    throw new InvalidOperationException("injected post-commit PATCH trap");
            }
            const int resultsOffset = ScriptPacketWire.HeaderSize +
                ScriptPacketWire.OwnerRevisionSize;
            const int usedBytes = resultsOffset + ScriptPacketWire.PatchResultSize;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerRevision(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerRevisionRecord(
                    OwnerA,
                    ChangedPatchResponse ? 11UL : _ownerARevision,
                    11,
                    12,
                    resultsOffset,
                    1));
            ScriptPacketWire.WritePatchResult(
                packet.Slice(resultsOffset),
                new ScriptPatchResultRecord(
                    MalformAfterPatchCommit ? FieldId + 1 : FieldId,
                    ChangedPatchResponse ? 14UL : _ownerAFieldRevision));
            if (AdvanceEpochOnPatch)
                _epoch++;
            return WriteHeader(
                packet,
                request,
                ScriptPacketFlags.Response,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                resultsOffset,
                ScriptPacketWire.PatchResultSize);
        }

        private uint WriteHeader(
            Span<byte> packet,
            ScriptPacketHeader request,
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
                    ScriptPacketStatus.Ok,
                    checked((uint)usedBytes),
                    checked((uint)usedBytes),
                    checked((uint)recordCount),
                    checked((uint)recordsOffset),
                    checked((uint)payloadOffset),
                    checked((uint)payloadLength),
                    request.RequestId,
                    request.TransactionId,
                    _epoch));
            return (uint)ScriptPacketStatus.Ok;
        }
    }

    private sealed class EpochReference : IAcaciaReferenceObject
    {
        private ReferenceAttachment _attachment;

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        public ulong AcaciaReferenceTypeId => 0x600;

        public ulong AcaciaReferenceLayoutId => 0x700;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
            => throw new NotSupportedException();

        public string AcaciaReferenceConcreteTypeName => "EpochReference";

        public ulong AcaciaReferenceConcreteTypeId => 0x600;

        public ulong AcaciaReferenceExpectedLayoutId => 0x700;

        public ulong AcaciaReferenceLayoutHash => 0x700;

        public ReadOnlyMemory<byte> AcaciaReferenceFixedBytes => ReadOnlyMemory<byte>.Empty;

        public IReadOnlyList<KeyValuePair<string, ReadOnlyMemory<byte>>>
            AcaciaReferenceDynamicFields => Array.Empty<KeyValuePair<string, ReadOnlyMemory<byte>>>();

        public IReadOnlyList<ScriptReferenceCapturedDynamicField>
            AcaciaReferenceDynamicFieldRecords => Array.Empty<ScriptReferenceCapturedDynamicField>();

        public IReadOnlyList<IAcaciaReferenceObject?> AcaciaReferenceChildren =>
            Array.Empty<IAcaciaReferenceObject?>();

        public void ClearAcaciaReferenceScratch()
        {
        }

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
            => _attachment = _attachment.Bind(
                entityBits,
                tableOwnerId,
                referenceId,
                typeId,
                layoutId);

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
            => _attachment = _attachment.Invalidate(
                entityBits,
                tableOwnerId,
                referenceId,
                typeId,
                layoutId);
    }
}
