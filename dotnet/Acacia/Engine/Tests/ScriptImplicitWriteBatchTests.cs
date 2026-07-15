using System.Buffers.Binary;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class ScriptImplicitWriteBatchTests : IDisposable
{
    private const uint FieldA = 1;
    private const uint FieldB = 2;
    private const uint FieldC = 3;
    private const uint FixedField = 4;
    private const uint FixedReferenceField = FixedField;
    private const int SecondFixedOffset = 2;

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
    public void DeferredOwnerEvictionRunsAfterImplicitWritesFlush()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);

        Assert.Null(ScriptBridge.GuardForDispatchPacket("destroy", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x13]);
            ScriptOwnerCache.DeferEviction(owner);
        }));

        Assert.Equal(1, exchange.PatchCount);
        Assert.Throws<InvalidOperationException>(() => owner.DynamicField(FieldA));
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
    public void PendingDynamicBytesAndMetadataSurviveResolvedReferenceFetchThenRollBack()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        ScriptCachedDynamicField initial = owner.DynamicReferenceField(FieldC);
        ulong initialVersion = initial.ManagedVersion;
        ulong initialRevision = initial.Revision;
        exchange.Operations.Clear();

        Assert.Null(ScriptBridge.GuardForDispatchPacket("pending-resolve", 1, () =>
        {
            owner.WriteDynamic(FieldC, [0xff, 0xff, 0xff, 0xff]);
            ScriptCachedDynamicField staged = owner.DynamicField(FieldC);
            ulong stagedVersion = staged.ManagedVersion;
            Assert.Equal(ScriptDynamicFieldFlags.IsNull, staged.Flags);

            ScriptCachedDynamicField resolved = owner.DynamicReferenceField(FieldC);

            Assert.Same(staged, resolved);
            Assert.Equal([0xff, 0xff, 0xff, 0xff], resolved.Bytes);
            Assert.Equal(ScriptDynamicFieldFlags.IsNull, resolved.Flags);
            Assert.Equal(initialRevision, resolved.Revision);
            Assert.Equal(stagedVersion, resolved.ManagedVersion);
            throw new InvalidOperationException("roll back after metadata-only fetch");
        }));

        Assert.Equal(["FETCH-METADATA:3"], exchange.Operations);
        Assert.Equal(0, exchange.PatchCount);
        ScriptCachedDynamicField rolledBack = owner.DynamicField(FieldC);
        Assert.Equal([0, 0, 0, 0], rolledBack.Bytes);
        Assert.Equal(ScriptDynamicFieldFlags.None, rolledBack.Flags);
        Assert.Equal(initialRevision, rolledBack.Revision);
        Assert.Equal(initialVersion, rolledBack.ManagedVersion);
    }

    [Fact]
    public void PendingFixedBytesSurviveMetadataOnlyResolvedReferenceFetchThenRollBack()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        Assert.Equal(0x10, owner.ReadFixed<int>(FixedField, 0, sizeof(int)));
        exchange.Operations.Clear();

        Assert.Null(ScriptBridge.GuardForDispatchPacket("pending-fixed-resolve", 1, () =>
        {
            owner.WriteFixed(FixedField, 0, sizeof(int), 0x20);
            Assert.Equal(0x20, owner.ReadFixed<int>(FixedField, 0, sizeof(int)));

            Assert.True(owner.TryGetResolvedReference(
                FixedField,
                ScriptResolvedReferenceRole.Fixed,
                0,
                out ScriptResolvedReferenceValue? resolved,
                out ScriptOwnerCache resolvedCache));
            Assert.NotNull(resolved);
            Assert.Same(owner, resolvedCache);
            Assert.Equal(ScriptResolvedReferenceFlags.Null, resolved.Record.Flags);
            Assert.Equal(0x20, owner.ReadFixed<int>(FixedField, 0, sizeof(int)));
            throw new InvalidOperationException("roll back after fixed metadata-only fetch");
        }));

        Assert.Equal(["FETCH-METADATA:FIXED"], exchange.Operations);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Equal(0x10, owner.ReadFixed<int>(FixedField, 0, sizeof(int)));
    }

    [Fact]
    public void ResolvedDynamicReadCommitsPriorWriteAndLaterFailureRollsBackNewBatch()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        bool? found = null;
        ScriptOwnerCache? resolvedCache = null;

        Assert.Null(ScriptBridge.GuardForDispatchPacket("pending-resolve", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            ScriptOwnerCache operationCache = owner.PrepareReferenceOperationTarget();
            found = operationCache.TryGetResolvedReference(
                FieldA,
                ScriptResolvedReferenceRole.DynamicElement,
                0,
                out _,
                out resolvedCache);
            resolvedCache.WriteDynamic(FieldA, [0x17]);
            throw new InvalidOperationException("callback failed after resolution boundary");
        }));

        Assert.Equal(false, found);
        Assert.Same(owner, resolvedCache);
        Assert.Equal(["PATCH:1", "FETCH:1"], exchange.Operations);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([0x16], owner.DynamicField(FieldA).Bytes);
    }

    [Fact]
    public void ResolutionDoesNotStartWhenImplicitWriteBoundaryFails()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.RejectNextPatch = true;
        bool resolutionReturned = false;

        ScriptPacketException fatal = Assert.IsType<ScriptPacketException>(
            ScriptBridge.GuardForDispatchPacket("pending-resolve-conflict", 1, () =>
            {
                owner.WriteDynamic(FieldA, [0x16]);
                _ = owner.PrepareReferenceOperationTarget().TryGetResolvedReference(
                    FieldA,
                    ScriptResolvedReferenceRole.DynamicElement,
                    0,
                    out _,
                    out _);
                resolutionReturned = true;
            }));

        Assert.Equal(ScriptPacketStatus.RevisionConflict, fatal.Status);
        Assert.True(fatal.Fatal);
        Assert.False(resolutionReturned);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Empty(exchange.Operations);
    }

    [Fact]
    public void ResolutionReacquiresCacheAfterBoundaryReset()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextPatch = true;
        bool? found = null;
        ScriptOwnerCache? resolvedCache = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("pending-resolve-reset", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            ScriptOwnerCache operationCache = owner.PrepareReferenceOperationTarget();
            found = operationCache.TryGetResolvedReference(
                FieldA,
                ScriptResolvedReferenceRole.DynamicElement,
                0,
                out _,
                out resolvedCache);
        });

        Assert.Null(fatal);
        Assert.Equal(false, found);
        Assert.NotNull(resolvedCache);
        Assert.NotSame(owner, resolvedCache);
        Assert.Equal(32UL, resolvedCache.GraphRevision);
        Assert.Equal([0x16], resolvedCache.DynamicField(FieldA).Bytes);
        Assert.Equal(["PATCH:1", "FETCH:1"], exchange.Operations);
        Assert.Throws<InvalidOperationException>(() => owner.DynamicField(FieldA));
    }

    [Fact]
    public void FixedReferenceResolutionFlushesGlobalImplicitWrites()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        bool? found = null;
        ScriptOwnerCache? resolvedCache = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("pending-fixed-resolve", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            ScriptOwnerCache operationCache = owner.PrepareReferenceOperationTarget();
            found = operationCache.TryGetResolvedReference(
                FixedReferenceField,
                ScriptResolvedReferenceRole.Fixed,
                0,
                out _,
                out resolvedCache);
        });

        Assert.Null(fatal);
        Assert.Equal(true, found);
        Assert.Same(owner, resolvedCache);
        Assert.Equal(["PATCH:1", "FETCH:fixed"], exchange.Operations);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([0x16], owner.DynamicField(FieldA).Bytes);
    }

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

    [Fact]
    public void PreparedDynamicReferenceFieldCreatesGlobalResolutionBoundary()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextPatch = true;
        byte[]? observed = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("dynamic-reference-boundary", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            observed = owner
                .PrepareReferenceOperationTarget()
                .DynamicReferenceField(FieldA)
                .Bytes
                .ToArray();
        });

        Assert.Null(fatal);
        Assert.Equal([0x16], observed);
        Assert.Equal(["PATCH:1", "FETCH:1"], exchange.Operations);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Throws<InvalidOperationException>(() => owner.DynamicField(FieldA));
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
            ScriptOwnerKey.ForScript(0xc01, 0xc02, 0xc03, 0xc04);
        internal static readonly ScriptOwnerKey SecondOwner =
            ScriptOwnerKey.ForScript(0xd01, 0xd02, 0xd03, 0xd04);

        private readonly Dictionary<uint, FieldState> _fields = new()
        {
            [FieldA] = new FieldState(
                [0x10],
                10,
                ScriptDynamicEncoding.Opaque,
                ScriptDynamicFieldFlags.None),
            [FieldB] = new FieldState(
                [0x20],
                20,
                ScriptDynamicEncoding.Opaque,
                ScriptDynamicFieldFlags.None),
            [FieldC] = new FieldState(
                [0, 0, 0, 0],
                30,
                ScriptDynamicEncoding.Scalar,
                ScriptDynamicFieldFlags.None),
        };
        private readonly byte[] _fixedBytes = [0x10, 0, 0, 0, 0, 0, 0, 0];
        private ulong _ownerRevision = 30;
        private ulong _fixedRevision = 31;
        private readonly byte[] _secondFixedBytes = new byte[sizeof(ulong)];
        private ulong _secondOwnerRevision = 50;
        private ulong _secondFixedRevision = 51;
        private ulong _storageEpoch = 40;

        internal bool RejectNextPatch { get; set; }

        internal bool ResetCachesOnNextPatch { get; set; }

        internal bool MutateSecondOwnerOnResetPatch { get; set; }

        internal bool MutateOwnerOnResetFetch { get; set; }

        internal bool ResetCachesOnNextFetch { get; set; }

        internal bool ReturnResolvedReference { get; set; }

        internal ulong InstallExpectedGraphRevision { get; private set; }

        internal int InstallCount { get; private set; }

        internal int SecondOwnerFixedFetchCount { get; private set; }

        internal int SecondOwnerPatchCount { get; private set; }

        internal ulong SecondOwnerRequestedFieldRevision { get; private set; }

        internal ulong SecondOwnerRequestedOwnerRevision { get; private set; }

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
                ScriptPacketOpcode.InstallHandles => WriteInstallRejected(packet, request),
                _ => throw new InvalidOperationException($"Unexpected opcode {request.Opcode}."),
            };
        }

        private uint WriteFetch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (query.Owner != Owner && query.Owner != SecondOwner)
                throw new InvalidOperationException("Unexpected implicit-batch FETCH request.");
            if (query.FieldCount == 0)
            {
                if (query.Owner == SecondOwner)
                    return WriteFixedFetch(packet, request, query.Owner);
                bool metadataOnlyFixed =
                    (query.Flags & ScriptFetchFlags.MetadataOnly) != 0;
                bool resolveFixed =
                    (query.Flags & ScriptFetchFlags.ResolveReferences) != 0;
                return metadataOnlyFixed || resolveFixed
                    ? WriteFixedFetch(packet, request, query)
                    : WriteFixedFetch(packet, request, query.Owner);
            }
            if (query.Owner != Owner)
                throw new InvalidOperationException("Unexpected second-owner dynamic FETCH request.");
            if ((query.Flags & ScriptFetchFlags.Fixed) != 0)
                throw new InvalidOperationException("Dynamic FETCH unexpectedly requested fixed bytes.");
            bool metadataOnly = (query.Flags & ScriptFetchFlags.MetadataOnly) != 0;
            var fieldIds = new uint[query.FieldCount];
            for (int index = 0; index < fieldIds.Length; index++)
            {
                fieldIds[index] = BinaryPrimitives.ReadUInt32LittleEndian(
                    packet.Slice(checked((int)query.FieldIdsOffset) + index * sizeof(uint)));
            }
            Operations.Add(
                metadataOnly
                    ? $"FETCH-METADATA:{string.Join(',', fieldIds)}"
                    : $"FETCH:{string.Join(',', fieldIds)}");
            if (ResetCachesOnNextFetch && MutateOwnerOnResetFetch)
            {
                MutateOwnerOnResetFetch = false;
                FieldState field = _fields[FieldB];
                _fields[FieldB] = new FieldState(
                    [0x22],
                    field.Revision + 1,
                    field.Encoding,
                    field.Flags);
                _ownerRevision++;
                _storageEpoch++;
            }

            bool includeReference = ReturnResolvedReference &&
                (query.Flags & ScriptFetchFlags.ResolveReferences) != 0 &&
                fieldIds.Contains(FieldA);
            int dynamicOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize;
            int metadataEnd = dynamicOffset +
                fieldIds.Length * ScriptPacketWire.DynamicFieldSize;
            int referencesOffset = includeReference
                ? ScriptPacketWire.Align8(metadataEnd)
                : 0;
            if (includeReference)
                metadataEnd = referencesOffset + ScriptPacketWire.ResolvedReferenceSize;
            int dataCursor = ScriptPacketWire.Align8(
                metadataEnd);
            var dataOffsets = new int[fieldIds.Length];
            if (!metadataOnly)
            {
                for (int index = 0; index < fieldIds.Length; index++)
                {
                    dataOffsets[index] = dataCursor;
                    dataCursor = ScriptPacketWire.Align8(
                        dataCursor + _fields[fieldIds[index]].Bytes.Length);
                }
            }
            ReadOnlySpan<byte> referenceName = "Type"u8;
            int referenceNameOffset = includeReference ? dataCursor : 0;
            if (includeReference)
                dataCursor = ScriptPacketWire.Align8(dataCursor + referenceName.Length);
            int nameOffset = dataCursor;
            ReadOnlySpan<byte> name = "ImplicitBatch"u8;
            int usedBytes = nameOffset + name.Length;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    Owner,
                    _ownerRevision,
                    _fixedRevision,
                    32,
                    0,
                    0,
                    checked((uint)dynamicOffset),
                    checked((uint)fieldIds.Length),
                    checked((uint)referencesOffset),
                    includeReference ? 1U : 0U,
                    checked((uint)nameOffset),
                    checked((uint)name.Length)));
            for (int index = 0; index < fieldIds.Length; index++)
            {
                uint fieldId = fieldIds[index];
                FieldState field = _fields[fieldId];
                ScriptDynamicFieldFlags flags = field.Flags;
                if (ReturnResolvedReference && fieldId == FieldA)
                    flags |= ScriptDynamicFieldFlags.ContainsReferences;
                ScriptPacketWire.WriteDynamicField(
                    packet.Slice(dynamicOffset + index * ScriptPacketWire.DynamicFieldSize),
                    new ScriptDynamicFieldRecord(
                        fieldId,
                        field.Encoding,
                        flags,
                        field.Revision,
                        metadataOnly ? 0 : checked((uint)dataOffsets[index]),
                        metadataOnly ? 0 : checked((uint)field.Bytes.Length)));
                if (!metadataOnly)
                    field.Bytes.CopyTo(packet[dataOffsets[index]..]);
            }
            if (includeReference)
            {
                ScriptPacketWire.WriteResolvedReference(
                    packet.Slice(referencesOffset),
                    new ScriptResolvedReferenceRecord(
                        1,
                        FieldA,
                        0,
                        ScriptResolvedReferenceRole.DynamicElement,
                        ScriptResolvedReferenceFlags.NamePresent,
                        1,
                        0x500,
                        0x600,
                        0x700,
                        0,
                        checked((uint)referenceNameOffset),
                        checked((uint)referenceName.Length)));
                referenceName.CopyTo(packet[referenceNameOffset..]);
            }
            name.CopyTo(packet[nameOffset..]);
            ScriptPacketFlags responseFlags = ScriptPacketFlags.Response;
            if (ResetCachesOnNextFetch)
            {
                ResetCachesOnNextFetch = false;
                responseFlags |= ScriptPacketFlags.ResetCaches;
            }
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                responseFlags,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                dynamicOffset,
                usedBytes - dynamicOffset);
        }

        private uint WriteFixedFetch(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptOwnerKey owner)
        {
            bool secondOwner = owner == SecondOwner;
            Operations.Add(secondOwner ? "FETCH:fixed:second" : "FETCH:fixed");
            if (secondOwner)
                SecondOwnerFixedFetchCount++;
            int fixedOffset = ScriptPacketWire.Align8(
                ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize);
            const int fixedLength = sizeof(ulong);
            int nameOffset = ScriptPacketWire.Align8(fixedOffset + fixedLength);
            ReadOnlySpan<byte> name = "ImplicitBatch"u8;
            int usedBytes = nameOffset + name.Length;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    owner,
                    secondOwner ? _secondOwnerRevision : _ownerRevision,
                    secondOwner ? _secondFixedRevision : _fixedRevision,
                    secondOwner ? 52UL : 32UL,
                    checked((uint)fixedOffset),
                    fixedLength,
                    0,
                    0,
                    0,
                    0,
                    checked((uint)nameOffset),
                    checked((uint)name.Length)));
            if (secondOwner)
                _secondFixedBytes.CopyTo(packet[fixedOffset..]);
            else
                _fixedBytes.CopyTo(packet[fixedOffset..]);
            name.CopyTo(packet[nameOffset..]);
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                ScriptPacketFlags.Response,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                fixedOffset,
                usedBytes - fixedOffset);
        }

        private uint WriteFixedFetch(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptFetchQuery query)
        {
            if ((query.Flags & ScriptFetchFlags.Fixed) == 0)
                throw new InvalidOperationException("Empty FETCH did not request fixed bytes.");
            bool metadataOnly = (query.Flags & ScriptFetchFlags.MetadataOnly) != 0;
            bool resolveReferences =
                (query.Flags & ScriptFetchFlags.ResolveReferences) != 0;
            Operations.Add(metadataOnly ? "FETCH-METADATA:FIXED" : "FETCH:fixed");

            int payloadOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize;
            int referencesOffset = resolveReferences ? payloadOffset : 0;
            int cursor = resolveReferences
                ? referencesOffset + ScriptPacketWire.ResolvedReferenceSize
                : payloadOffset;
            int fixedOffset = metadataOnly
                ? 0
                : ScriptPacketWire.Align8(cursor);
            if (!metadataOnly)
                cursor = fixedOffset + _fixedBytes.Length;
            int nameOffset = ScriptPacketWire.Align8(cursor);
            ReadOnlySpan<byte> name = "ImplicitBatch"u8;
            int usedBytes = nameOffset + name.Length;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    Owner,
                    _ownerRevision,
                    _fixedRevision,
                    32,
                    metadataOnly ? 0 : checked((uint)fixedOffset),
                    metadataOnly ? 0 : checked((uint)_fixedBytes.Length),
                    0,
                    0,
                    resolveReferences ? checked((uint)referencesOffset) : 0,
                    resolveReferences ? 1U : 0,
                    checked((uint)nameOffset),
                    checked((uint)name.Length)));
            if (resolveReferences)
            {
                ScriptPacketWire.WriteResolvedReference(
                    packet.Slice(referencesOffset),
                    new ScriptResolvedReferenceRecord(
                        1,
                        FixedField,
                        0,
                        ScriptResolvedReferenceRole.Fixed,
                        ScriptResolvedReferenceFlags.Null,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0));
            }
            if (!metadataOnly)
                _fixedBytes.CopyTo(packet[fixedOffset..]);
            name.CopyTo(packet[nameOffset..]);
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                ScriptPacketFlags.Response,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                payloadOffset,
                usedBytes - payloadOffset);
        }

        private uint WritePatch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptPatchOwnerRecord owner = ScriptPacketWire.ReadPatchOwner(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (owner.Owner == SecondOwner)
                return WriteSecondOwnerFixedPatch(packet, request, owner);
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
            var resultRevisions = new ulong[owner.PatchCount];
            bool changed = false;
            for (int index = 0; index < mutations.Length; index++)
            {
                ScriptMutationPatchRecord mutation = ScriptPacketWire.ReadMutationPatch(
                    packet.Slice(
                        checked((int)owner.PatchesOffset) +
                        index * ScriptPacketWire.MutationPatchSize));
                byte[] value = packet.Slice(
                    checked((int)mutation.ValueOffset),
                    checked((int)mutation.ValueLength)).ToArray();
                if (mutation.FieldId == FixedReferenceField)
                {
                    if (mutation.ExpectedFieldRevision != _fixedRevision || value.Length != 2)
                    {
                        throw new InvalidOperationException(
                            "Unexpected implicit-batch fixed field revision or width.");
                    }
                    if (!_fixedBytes.AsSpan(SecondFixedOffset, value.Length).SequenceEqual(value))
                    {
                        value.CopyTo(_fixedBytes, SecondFixedOffset);
                        _fixedRevision++;
                        changed = true;
                    }
                    resultRevisions[index] = _fixedRevision;
                }
                else
                {
                    FieldState field = _fields[mutation.FieldId];
                    if (mutation.ExpectedFieldRevision != field.Revision)
                        throw new InvalidOperationException("Unexpected implicit-batch field revision.");
                    if (!field.Bytes.AsSpan().SequenceEqual(value))
                    {
                        ScriptDynamicFieldFlags flags =
                            field.Encoding == ScriptDynamicEncoding.Opaque
                                ? field.Flags
                                : value.Length >= sizeof(int) &&
                                    BinaryPrimitives.ReadInt32LittleEndian(value) == -1
                                    ? field.Flags | ScriptDynamicFieldFlags.IsNull
                                    : field.Flags & ~ScriptDynamicFieldFlags.IsNull;
                        field = new FieldState(
                            value,
                            field.Revision + 1,
                            field.Encoding,
                            flags);
                        _fields[mutation.FieldId] = field;
                        changed = true;
                    }
                    resultRevisions[index] = field.Revision;
                }
                mutations[index] = mutation;
                fieldIds[index] = mutation.FieldId;
            }
            PatchedFieldIds.Add(fieldIds);
            Operations.Add($"PATCH:{string.Join(',', fieldIds)}");
            ScriptPacketFlags responseFlags = ScriptPacketFlags.Response;
            if (ResetCachesOnNextPatch)
            {
                ResetCachesOnNextPatch = false;
                responseFlags |= ScriptPacketFlags.ResetCaches;
                if (MutateSecondOwnerOnResetPatch)
                {
                    MutateSecondOwnerOnResetPatch = false;
                    _secondFixedBytes[0] = 0x77;
                    _secondOwnerRevision++;
                    _secondFixedRevision++;
                }
            }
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
                    _fixedRevision,
                    32,
                    checked((uint)resultsOffset),
                    checked((uint)mutations.Length)));
            for (int index = 0; index < mutations.Length; index++)
            {
                ScriptPacketWire.WritePatchResult(
                    packet.Slice(resultsOffset + index * ScriptPacketWire.PatchResultSize),
                    new ScriptPatchResultRecord(
                        mutations[index].FieldId,
                        resultRevisions[index]));
            }
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                responseFlags,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                resultsOffset,
                usedBytes - resultsOffset);
        }

        private uint WriteSecondOwnerFixedPatch(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptPatchOwnerRecord owner)
        {
            if (owner.PatchCount != 1)
                throw new InvalidOperationException("Unexpected second-owner PATCH request.");
            ScriptMutationPatchRecord mutation = ScriptPacketWire.ReadMutationPatch(
                packet.Slice(checked((int)owner.PatchesOffset)));
            if (mutation.FieldId != FixedReferenceField)
                throw new InvalidOperationException("Unexpected second-owner fixed PATCH field.");
            PatchCount++;
            SecondOwnerPatchCount++;
            Operations.Add("PATCH:fixed:second");
            SecondOwnerRequestedOwnerRevision = owner.ExpectedOwnerRevision;
            SecondOwnerRequestedFieldRevision = mutation.ExpectedFieldRevision;
            if (owner.ExpectedOwnerRevision != _secondOwnerRevision ||
                mutation.ExpectedFieldRevision != _secondFixedRevision)
            {
                return WriteFailure(packet, request, "second-owner revision conflict"u8);
            }
            byte[] value = packet.Slice(
                checked((int)mutation.ValueOffset),
                checked((int)mutation.ValueLength)).ToArray();
            if (value.Length != 2)
                throw new InvalidOperationException("Unexpected second-owner fixed PATCH width.");
            bool changed = !_secondFixedBytes.AsSpan(
                SecondFixedOffset,
                value.Length).SequenceEqual(value);
            value.CopyTo(_secondFixedBytes, SecondFixedOffset);
            if (changed)
            {
                _secondOwnerRevision++;
                _secondFixedRevision++;
                _storageEpoch++;
            }

            int resultsOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerRevisionSize;
            int usedBytes = resultsOffset + ScriptPacketWire.PatchResultSize;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerRevision(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerRevisionRecord(
                    SecondOwner,
                    _secondOwnerRevision,
                    _secondFixedRevision,
                    52,
                    checked((uint)resultsOffset),
                    1));
            ScriptPacketWire.WritePatchResult(
                packet.Slice(resultsOffset),
                new ScriptPatchResultRecord(
                    FixedReferenceField,
                    _secondFixedRevision));
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                ScriptPacketFlags.Response,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                resultsOffset,
                ScriptPacketWire.PatchResultSize);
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

        private uint WriteInstallRejected(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptInstallHandleRequestRecord install =
                ScriptPacketWire.ReadInstallHandleRequest(
                    packet.Slice(ScriptPacketWire.HeaderSize));
            InstallCount++;
            InstallExpectedGraphRevision = install.ExpectedGraphRevision;
            ReadOnlySpan<byte> detail = "rejected"u8;
            int usedBytes = ScriptPacketWire.HeaderSize + detail.Length;
            packet[..usedBytes].Clear();
            detail.CopyTo(packet[ScriptPacketWire.HeaderSize..]);
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.HandleRejected,
                ScriptPacketFlags.Response,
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

        private sealed record FieldState(
            byte[] Bytes,
            ulong Revision,
            ScriptDynamicEncoding Encoding,
            ScriptDynamicFieldFlags Flags);
    }

    private sealed class ResolutionTestReference : IAcaciaReferenceObject
    {
        private ReferenceAttachment _attachment;

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        public ulong AcaciaReferenceTypeId => 0x600;

        public ulong AcaciaReferenceLayoutId => 0x700;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
            => throw new NotSupportedException();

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
