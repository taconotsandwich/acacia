using Acacia.Engine;
using System.Reflection;
using Xunit;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class ScriptOwnerCacheEpochTests : IDisposable
{
    private const uint FieldId = 1;

    public ScriptOwnerCacheEpochTests()
    {
        ScriptDispatchPacket.OverlayBeginForTests = static () => { };
        ScriptDispatchPacket.OverlayEndForTests = static () => { };
    }

    public void Dispose()
    {
        ScriptDispatchPacket.OverlayBeginForTests = null;
        ScriptDispatchPacket.OverlayEndForTests = null;
        ScriptOwnerCache.EvictAll();
    }

    [Fact]
    public void Fetch_epoch_change_retries_unchanged_and_evicts_sibling_owner()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache ownerA = ScriptOwnerCache.For(EpochExchange.OwnerA, transport);
        ScriptOwnerCache ownerB = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);

        Assert.Equal([0xa0], ownerA.DynamicField(FieldId).Bytes);
        Assert.Equal([0xb0], ownerB.DynamicField(FieldId).Bytes);
        exchange.MutateOwnerB();

        ownerA.WriteBatch([
            new ScriptBatchFieldWrite(FieldId, FixedOffset: -1, new byte[] { 0xa0 }),
        ]);

        Assert.Equal([0UL, 10UL, 0UL], exchange.OwnerAKnownRevisions);
        Assert.Throws<InvalidOperationException>(() => ownerB.DynamicField(FieldId));
        ScriptOwnerCache refreshedB = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        Assert.Equal([0xb1], refreshedB.DynamicField(FieldId).Bytes);
    }

    [Fact]
    public void Noop_patch_with_advanced_epoch_evicts_sibling_owner()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange { AdvanceEpochOnPatch = true };
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache ownerA = ScriptOwnerCache.For(EpochExchange.OwnerA, transport);
        ScriptOwnerCache ownerB = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);

        Assert.Equal([0xa0], ownerA.DynamicField(FieldId).Bytes);
        Assert.Equal([0xb0], ownerB.DynamicField(FieldId).Bytes);
        ownerA.WriteBatch([
            new ScriptBatchFieldWrite(FieldId, FixedOffset: -1, new byte[] { 0xa0 }),
        ]);

        Assert.Equal([0UL, 10UL], exchange.OwnerAKnownRevisions);
        Assert.Throws<InvalidOperationException>(() => ownerB.DynamicField(FieldId));
    }

    [Fact]
    public void Postcommit_epoch_evicts_an_owner_refilled_during_destroy()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache initial = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        Assert.Equal([0xb0], initial.DynamicField(FieldId).Bytes);

        exchange.BeginNetworkMutation();
        ScriptOwnerCache.ObserveStorageEpoch(exchange.Epoch, reset: false);
        Assert.Throws<InvalidOperationException>(() => initial.DynamicField(FieldId));
        ScriptOwnerCache refilledDuringDestroy = ScriptOwnerCache.For(
            EpochExchange.OwnerB,
            transport);
        Assert.Equal([0xb0], refilledDuringDestroy.DynamicField(FieldId).Bytes);

        exchange.CommitOwnerBWithPostcommitEpoch();
        ScriptOwnerCache.ObserveStorageEpoch(exchange.Epoch, reset: false);
        Assert.Throws<InvalidOperationException>(() =>
            refilledDuringDestroy.DynamicField(FieldId));
        ScriptOwnerCache refreshed = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        Assert.Equal([0xb1], refreshed.DynamicField(FieldId).Bytes);
    }

    [Fact]
    public void Changed_patch_without_advanced_epoch_is_fatal()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange { ChangedPatchResponse = true };
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache ownerA = ScriptOwnerCache.For(EpochExchange.OwnerA, transport);
        ScriptOwnerCache ownerB = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);

        Assert.Equal([0xa0], ownerA.DynamicField(FieldId).Bytes);
        Assert.Equal([0xb0], ownerB.DynamicField(FieldId).Bytes);
        Assert.Throws<ScriptDispatchFatalException>(() =>
            ownerA.WriteBatch([
                new ScriptBatchFieldWrite(FieldId, FixedOffset: -1, new byte[] { 0xa1 }),
            ]));
        Assert.Throws<InvalidOperationException>(() => ownerB.DynamicField(FieldId));
    }

    [Fact]
    public void Same_epoch_fetch_revision_change_is_fatal_and_evicts_sibling_owner()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache ownerA = ScriptOwnerCache.For(EpochExchange.OwnerA, transport);
        ScriptOwnerCache ownerB = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        Assert.Equal([0xa0], ownerA.DynamicField(FieldId).Bytes);
        Assert.Equal([0xb0], ownerB.DynamicField(FieldId).Bytes);
        exchange.ReturnMismatchedSameEpochFetch = true;

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ownerA.WriteBatch([
                new ScriptBatchFieldWrite(FieldId, FixedOffset: -1, new byte[] { 0xa0 }),
            ]));

        Assert.Throws<InvalidOperationException>(() => ownerA.DynamicField(FieldId));
        Assert.Throws<InvalidOperationException>(() => ownerB.DynamicField(FieldId));
    }

    [Fact]
    public void Changed_patch_updates_metadata_for_a_same_epoch_full_fetch()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange { CommitChangedPatch = true };
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache ownerA = ScriptOwnerCache.For(EpochExchange.OwnerA, transport);
        Assert.Equal([0xa0], ownerA.DynamicField(FieldId).Bytes);

        ownerA.WriteBatch([
            new ScriptBatchFieldWrite(FieldId, FixedOffset: -1, new byte[] { 0xa1 }),
        ]);
        exchange.ReturnFullSameEpochFetch = true;
        ownerA.WriteBatch([
            new ScriptBatchFieldWrite(FieldId, FixedOffset: -1, new byte[] { 0xa1 }),
        ]);

        Assert.Equal([0xa1], ownerA.DynamicField(FieldId).Bytes);
        Assert.Equal([0UL, 10UL, 11UL], exchange.OwnerAKnownRevisions);
    }

    [Fact]
    public void Resolved_scope_comparison_ignores_packet_locations_and_occurrence_numbers()
    {
        var key = new ScriptResolvedReferenceKey(
            FieldId,
            ScriptResolvedReferenceRole.DynamicElement,
            8);
        var existing = new Dictionary<ScriptResolvedReferenceKey, ScriptResolvedReferenceValue>
        {
            [key] = new ScriptResolvedReferenceValue(
                new ScriptResolvedReferenceRecord(
                    1,
                    FieldId,
                    8,
                    ScriptResolvedReferenceRole.DynamicElement,
                    ScriptResolvedReferenceFlags.HandlePresent |
                        ScriptResolvedReferenceFlags.NamePresent,
                    20,
                    30,
                    40,
                    50,
                    60,
                    200,
                    9),
                "Reference"),
        };
        var parsed = new Dictionary<ScriptResolvedReferenceKey, ScriptResolvedReferenceValue>
        {
            [key] = new ScriptResolvedReferenceValue(
                new ScriptResolvedReferenceRecord(
                    99,
                    FieldId,
                    8,
                    ScriptResolvedReferenceRole.DynamicElement,
                    ScriptResolvedReferenceFlags.HandlePresent |
                        ScriptResolvedReferenceFlags.NamePresent,
                    20,
                    30,
                    40,
                    50,
                    60,
                    400,
                    9),
                "Reference"),
        };

        Assert.True(ScriptOwnerCache.ResolvedScopeMatches(
            existing,
            parsed,
            static candidate => candidate.FieldId == FieldId));

        ScriptResolvedReferenceValue value = parsed[key];
        parsed[key] = value with { Record = value.Record with { ReferenceId = 21 } };
        Assert.False(ScriptOwnerCache.ResolvedScopeMatches(
            existing,
            parsed,
            static candidate => candidate.FieldId == FieldId));
    }

    [Fact]
    public void Patch_transport_trap_evicts_all_caches_and_committed_state_is_refetchable()
    {
        AssertAmbiguousCommittedPatch(new EpochExchange { ThrowAfterPatchCommit = true });
    }

    [Fact]
    public void Malformed_successful_patch_evicts_all_caches_and_committed_state_is_refetchable()
    {
        AssertAmbiguousCommittedPatch(new EpochExchange { MalformAfterPatchCommit = true });
    }

    [Fact]
    public void Fetch_transport_trap_evicts_all_owner_caches()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache ownerA = ScriptOwnerCache.For(EpochExchange.OwnerA, transport);
        ScriptOwnerCache ownerB = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        Assert.Equal([0xa0], ownerA.DynamicField(FieldId).Bytes);
        Assert.Equal([0xb0], ownerB.DynamicField(FieldId).Bytes);
        exchange.ThrowOnNextFetch = true;

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ownerA.WriteBatch([
                new ScriptBatchFieldWrite(FieldId, FixedOffset: -1, new byte[] { 0xa0 }),
            ]));

        Assert.Throws<InvalidOperationException>(() => ownerA.DynamicField(FieldId));
        Assert.Throws<InvalidOperationException>(() => ownerB.DynamicField(FieldId));
    }

    [Fact]
    public void Reference_resolving_fetch_cannot_return_unchanged_for_known_revision_zero()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange { ReturnUnchangedForReferenceFetch = true };
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache ownerA = ScriptOwnerCache.For(EpochExchange.OwnerA, transport);
        ScriptOwnerCache ownerB = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        Assert.Equal([0xb0], ownerB.DynamicField(FieldId).Bytes);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ownerA.DynamicReferenceField(FieldId));

        Assert.Throws<InvalidOperationException>(() => ownerB.DynamicField(FieldId));
    }

    [Fact]
    public void Zero_observed_epoch_evicts_all_caches_before_fatal_is_caught()
    {
        AssertInvalidObservedEpoch(0);
    }

    [Fact]
    public void Regressing_observed_epoch_evicts_all_caches_before_fatal_is_caught()
    {
        AssertInvalidObservedEpoch(9);
    }

    private static void AssertInvalidObservedEpoch(ulong invalidEpoch)
    {
        ScriptOwnerCache.EvictAll();
        var transport = new ScriptPacketTransport(new EpochExchange());
        ScriptOwnerCache source = ScriptOwnerCache.For(EpochExchange.OwnerA, transport);
        ScriptOwnerCache sibling = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        source.UpdateGraphRevision(1);
        sibling.UpdateGraphRevision(1);
        ScriptOwnerCache.ObserveStorageEpoch(10, reset: false);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptOwnerCache.ObserveStorageEpoch(invalidEpoch, reset: false));
        Assert.Throws<InvalidOperationException>(() => source.UpdateGraphRevision(2));
        Assert.Throws<InvalidOperationException>(() => sibling.UpdateGraphRevision(2));
    }

    [Fact]
    public unsafe void HigherEpochRetirementDispatchEvictsAnUnrelatedSurvivingOwnerCache()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache surviving = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        Assert.Equal([0xb0], surviving.DynamicField(FieldId).Bytes);

        const ulong entityBits = 0xc01;
        const ulong tableOwnerId = 0xc02;
        const ulong referenceId = 1;
        const ulong typeId = 0x600;
        const ulong layoutId = 0x700;
        var reference = new EpochReference();
        reference.BindAcaciaReference(
            entityBits,
            tableOwnerId,
            referenceId,
            typeId,
            layoutId);
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(reference);
        ulong handleBits = unchecked((ulong)RuntimeGCHandle.ToIntPtr(handle).ToInt64());
        try
        {
            var packet = new byte[ScriptPacketWire.HeaderSize + ScriptPacketWire.MaxUtf8Bytes];
            ScriptPacketWire.WriteHeader(
                packet,
                new ScriptPacketHeader(
                    ScriptPacketOpcode.DispatchControl,
                    ScriptPacketFlags.None,
                    ScriptPacketStatus.Ok,
                    144,
                    0,
                    1,
                    ScriptPacketWire.HeaderSize,
                    96,
                    ScriptPacketWire.RetirementIdentitySize,
                    91,
                    0,
                    11));
            ScriptPacketWire.WriteDispatchControl(
                packet.AsSpan(ScriptPacketWire.HeaderSize),
                new ScriptDispatchControlRecord(
                    ScriptDispatchControlKind.RetireReferences,
                    96,
                    1,
                    1,
                    entityBits));
            ScriptPacketWire.WriteRetirementIdentity(
                packet.AsSpan(96),
                new ScriptRetirementIdentityRecord(
                    tableOwnerId,
                    referenceId,
                    typeId,
                    layoutId,
                    handleBits,
                    ScriptRetirementReason.Sweep));

            fixed (byte* pointer = packet)
            {
                Assert.Equal(
                    (uint)ScriptPacketStatus.Ok,
                    ScriptDispatchPacket.Invoke((nint)pointer, checked((uint)packet.Length)));
            }

            Assert.Throws<InvalidOperationException>(() => surviving.DynamicField(FieldId));
            Assert.False(reference.AcaciaReferenceAttachment.IsAttached);
        }
        finally
        {
            if (reference.AcaciaReferenceAttachment.IsAttached)
            {
                reference.InvalidateAcaciaReference(
                    entityBits,
                    tableOwnerId,
                    referenceId,
                    typeId,
                    layoutId);
                handle.Free();
            }
            ScriptOwnerCache.EvictAll();
        }
    }

    [Fact]
    public void ThrowingDestroyStillEvictsItsOwnerCacheAndFreesItsHandle()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new EpochExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache cache = ScriptOwnerCache.For(EpochExchange.OwnerB, transport);
        Assert.Equal([0xb0], cache.DynamicField(FieldId).Bytes);
        var behaviour = new DispatchPacketThrowingDestroyScript();
        typeof(AcaciaScript)
            .GetField("_ownerCache", BindingFlags.Instance | BindingFlags.NonPublic)!
            .SetValue(behaviour, cache);
        ulong handle = MarshalHelper.Alloc(behaviour);
        PlayModeRuntime.TrackGCHandle(handle);
        try
        {
            Assert.Throws<InvalidOperationException>(() =>
                ScriptBridge.InvokeDestroy(handle, EpochExchange.OwnerB.EntityBits));

            Assert.Throws<InvalidOperationException>(() => cache.DynamicField(FieldId));
            Assert.Null(MarshalHelper.GetBehaviour(handle));
            Assert.Null(AcaciaScript.Current);
        }
        finally
        {
            if (MarshalHelper.GetBehaviour(handle) is not null)
                MarshalHelper.Free(handle);
            ScriptOwnerCache.EvictAll();
        }
    }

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
