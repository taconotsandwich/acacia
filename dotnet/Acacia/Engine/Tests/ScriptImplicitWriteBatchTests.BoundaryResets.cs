using System.Buffers.Binary;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;
public sealed partial class ScriptImplicitWriteBatchTests {

    [Fact]
    public void BoundaryResetResolutionInstallsWithRefreshedGraphRevision()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        exchange.ReturnResolvedReference = true;
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextPatch = true;
        bool? found = null;
        ScriptResolvedReferenceValue? resolvedValue = null;
        ScriptOwnerCache? resolvedCache = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("pending-resolve-install", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            ScriptOwnerCache operationCache = owner.PrepareReferenceOperationTarget();
            found = operationCache.TryGetResolvedReference(
                FieldA,
                ScriptResolvedReferenceRole.DynamicElement,
                0,
                out resolvedValue,
                out resolvedCache);
        });

        Assert.Null(fatal);
        Assert.Equal(true, found);
        Assert.NotNull(resolvedValue);
        Assert.NotNull(resolvedCache);
        Assert.NotSame(owner, resolvedCache);
        Assert.Equal(32UL, resolvedCache.GraphRevision);

        var candidate = new ResolutionTestReference();
        ScriptPacketException rejected = Assert.Throws<ScriptPacketException>(() =>
            ScriptReferenceHandleRegistry.Resolve(
                resolvedCache,
                resolvedValue,
                (_, _) => ReferenceFactoryResult.Created(candidate)));

        Assert.Equal(ScriptPacketStatus.HandleRejected, rejected.Status);
        Assert.Equal(1, exchange.InstallCount);
        Assert.Equal(32UL, exchange.InstallExpectedGraphRevision);
        Assert.True(candidate.AcaciaReferenceAttachment.IsCollected);
    }

    [Fact]
    public void MultiOwnerFlushRehydratesLaterFixedWriteAfterReset()
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache first = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
        ScriptOwnerCache second = ScriptOwnerCache.For(
            ImplicitBatchExchange.SecondOwner,
            transport);
        _ = first.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextPatch = true;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("multi-owner-reset", 1, () =>
        {
            first.WriteDynamic(FieldA, [0x16]);
            second.WriteFixedBytes(
                FixedReferenceField,
                SecondFixedOffset,
                [0xaa, 0xbb]);
        });

        Assert.Null(fatal);
        Assert.Equal(2, exchange.PatchCount);
        Assert.Equal(2, exchange.SecondOwnerFixedFetchCount);
        Assert.Equal(1, exchange.SecondOwnerPatchCount);
        ScriptOwnerCache refreshedFirst = ScriptOwnerCache.For(
            ImplicitBatchExchange.Owner,
            transport);
        ScriptOwnerCache refreshedSecond = ScriptOwnerCache.For(
            ImplicitBatchExchange.SecondOwner,
            transport);
        Assert.Equal([0x16], refreshedFirst.DynamicField(FieldA).Bytes);
        Assert.Equal(
            new byte[] { 0, 0, 0xaa, 0xbb, 0, 0, 0, 0 },
            refreshedSecond.ReadFixedBytes(
                FixedReferenceField,
                0,
                sizeof(ulong)).ToArray());
    }

    [Fact]
    public void MultiOwnerRehydrationPreservesOriginalRevisionConflict()
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache first = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
        ScriptOwnerCache second = ScriptOwnerCache.For(
            ImplicitBatchExchange.SecondOwner,
            transport);
        _ = first.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextPatch = true;
        exchange.MutateSecondOwnerOnResetPatch = true;

        ScriptPacketException fatal = Assert.IsType<ScriptPacketException>(
            ScriptBridge.GuardForDispatchPacket("multi-owner-reset-conflict", 1, () =>
            {
                first.WriteDynamic(FieldA, [0x16]);
                second.WriteFixedBytes(
                    FixedReferenceField,
                    SecondFixedOffset,
                    [0xaa, 0xbb]);
            }));

        Assert.Equal(ScriptPacketStatus.RevisionConflict, fatal.Status);
        Assert.True(fatal.Fatal);
        Assert.Equal(50UL, exchange.SecondOwnerRequestedOwnerRevision);
        Assert.Equal(51UL, exchange.SecondOwnerRequestedFieldRevision);
        Assert.Equal(2, exchange.SecondOwnerFixedFetchCount);
        Assert.Equal(1, exchange.SecondOwnerPatchCount);
        ScriptOwnerCache refreshed = ScriptOwnerCache.For(
            ImplicitBatchExchange.SecondOwner,
            transport);
        Assert.Equal(
            new byte[] { 0x77, 0, 0, 0, 0, 0, 0, 0 },
            refreshed.ReadFixedBytes(
                FixedReferenceField,
                0,
                sizeof(ulong)).ToArray());
    }

    [Fact]
    public void SameOwnerResetMergesReplacementCacheWritesIntoOnePatch()
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache owner = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextFetch = true;
        ScriptOwnerCache? replacement = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("same-owner-reset", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            _ = owner.DynamicField(FieldB);
            replacement = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
            replacement.WriteDynamic(FieldB, [0x26]);
        });

        Assert.Null(fatal);
        Assert.NotNull(replacement);
        Assert.NotSame(owner, replacement);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([FieldA, FieldB], exchange.PatchedFieldIds.Single());
        Assert.Equal(["FETCH:2", "FETCH:1", "PATCH:1,2"], exchange.Operations);
        Assert.Equal([0x16], replacement.DynamicField(FieldA).Bytes);
        Assert.Equal([0x26], replacement.DynamicField(FieldB).Bytes);
    }

    [Fact]
    public void SameOwnerResetCoalescesSameFieldLastValueAcrossCaches()
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache owner = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextFetch = true;
        ScriptOwnerCache? replacement = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("same-owner-reset-coalesce", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            _ = owner.DynamicField(FieldB);
            replacement = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
            replacement.WriteDynamic(FieldA, [0x17]);
        });

        Assert.Null(fatal);
        Assert.NotNull(replacement);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([FieldA], exchange.PatchedFieldIds.Single());
        Assert.Equal(["FETCH:2", "FETCH:1", "PATCH:1"], exchange.Operations);
        Assert.Equal([0x17], replacement.DynamicField(FieldA).Bytes);
        Assert.Equal([0x20], replacement.DynamicField(FieldB).Bytes);
    }

    [Fact]
    public void SameOwnerResetRebuildsFixedBlobWithLatestCrossCacheValue()
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache owner = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
        _ = owner.ReadFixedBytes(FixedReferenceField, 0, sizeof(ulong));
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextFetch = true;
        ScriptOwnerCache? replacement = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("same-owner-fixed-reset", 1, () =>
        {
            owner.WriteFixedBytes(
                FixedReferenceField,
                SecondFixedOffset,
                [0xaa, 0xbb]);
            _ = owner.DynamicField(FieldB);
            replacement = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
            replacement.WriteFixedBytes(
                FixedReferenceField,
                SecondFixedOffset,
                [0xcc, 0xdd]);
        });

        Assert.Null(fatal);
        Assert.NotNull(replacement);
        Assert.NotSame(owner, replacement);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([FixedReferenceField], exchange.PatchedFieldIds.Single());
        Assert.Equal(
            ["FETCH:2", "FETCH:fixed", "PATCH:4"],
            exchange.Operations);
        Assert.Equal(
            new byte[] { 0x10, 0, 0xcc, 0xdd, 0, 0, 0, 0 },
            replacement.ReadFixedBytes(
                FixedReferenceField,
                0,
                sizeof(ulong)).ToArray());
    }

    [Fact]
    public void SameOwnerResetRollbackDiscardsPendingStateFromEveryCache()
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache owner = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextFetch = true;
        ScriptOwnerCache? replacement = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("same-owner-reset-rollback", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            _ = owner.DynamicField(FieldB);
            replacement = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
            replacement.WriteDynamic(FieldB, [0x26]);
            throw new InvalidOperationException("callback failed after same-owner reset");
        });

        Assert.Null(fatal);
        Assert.NotNull(replacement);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Equal(["FETCH:2"], exchange.Operations);
        Assert.Equal([0x10], replacement.DynamicField(FieldA).Bytes);
        Assert.Equal([0x20], replacement.DynamicField(FieldB).Bytes);
    }

    [Fact]
    public void RevisionDisagreementRegistersBeforePendingMutation()
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache owner = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextFetch = true;
        exchange.MutateOwnerOnResetFetch = true;
        ScriptOwnerCache? replacement = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("same-owner-revision-change", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            _ = owner.DynamicField(FieldB);
            replacement = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
            replacement.WriteDynamic(FieldB, [0x26]);
        });

        Assert.Null(fatal);
        Assert.NotNull(replacement);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Equal(["FETCH:2"], exchange.Operations);
        Assert.Equal([0x10], replacement.DynamicField(FieldA).Bytes);
        Assert.Equal([0x22], replacement.DynamicField(FieldB).Bytes);
    }

    [Fact]
    public void CaughtWriteBatchMetadataFailureDoesNotRegisterEarlierFields()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        _ = owner.ReadFixedBytes(FixedReferenceField, 0, sizeof(ulong));
        exchange.Operations.Clear();
        bool caught = false;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("atomic-write-batch", 1, () =>
        {
            owner.WriteFixedBytes(
                FixedReferenceField,
                SecondFixedOffset,
                [0xaa, 0xbb]);
            try
            {
                owner.WriteBatch(
                [
                    new ScriptBatchFieldWrite(FieldA, -1, new byte[] { 0x16 }),
                    new ScriptBatchFieldWrite(
                        FixedReferenceField,
                        SecondFixedOffset + 1,
                        new byte[] { 0xcc, 0xdd }),
                ]);
            }
            catch (InvalidOperationException)
            {
                caught = true;
            }
        });

        Assert.Null(fatal);
        Assert.True(caught);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([FixedReferenceField], exchange.PatchedFieldIds.Single());
        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);
        Assert.Equal(
            new byte[] { 0x10, 0, 0xaa, 0xbb, 0, 0, 0, 0 },
            owner.ReadFixedBytes(
                FixedReferenceField,
                0,
                sizeof(ulong)).ToArray());
    }

    [Fact]
    public void ResolutionReacquiresAfterPrecedingFetchResetWithoutPendingWrites()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        exchange.ResetCachesOnNextFetch = true;

        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);
        bool found = owner
            .PrepareReferenceOperationTarget()
            .TryGetResolvedReference(
                FieldA,
                ScriptResolvedReferenceRole.DynamicElement,
                0,
                out _,
                out ScriptOwnerCache resolvedCache);

        Assert.False(found);
        Assert.NotSame(owner, resolvedCache);
        Assert.Equal(32UL, resolvedCache.GraphRevision);
        Assert.Equal(["FETCH:1", "FETCH:1"], exchange.Operations);
        Assert.Throws<InvalidOperationException>(() => owner.DynamicField(FieldA));
    }
}
