using Acacia.Engine;
using System.Reflection;
using Xunit;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed partial class ScriptOwnerCacheEpochTests : IDisposable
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
}
