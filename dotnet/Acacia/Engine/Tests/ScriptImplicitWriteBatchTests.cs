using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed partial class ScriptImplicitWriteBatchTests : IDisposable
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
                owner.WriteBatch([new ScriptBatchFieldWrite(FieldB, -1, new byte[] { 0x25 })]);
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

        Assert.Null(
            ScriptBridge.GuardForDispatchPacket("no-write", 1, static () =>
                Assert.False(ScriptOwnerCache.ImplicitWriteBatchAllocatedForTests)
            )
        );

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

                Assert.True(
                    owner.TryGetResolvedReference(
                        FixedField,
                        ScriptResolvedReferenceRole.Fixed,
                        0,
                        out ScriptResolvedReferenceValue? resolved,
                        out ScriptOwnerCache resolvedCache
                    )
                );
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
                    out resolvedCache
                );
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
                _ = owner
                    .PrepareReferenceOperationTarget()
                    .TryGetResolvedReference(FieldA, ScriptResolvedReferenceRole.DynamicElement, 0, out _, out _);
                resolutionReturned = true;
            })
        );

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
                out resolvedCache
            );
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
                out resolvedCache
            );
        });

        Assert.Null(fatal);
        Assert.Equal(true, found);
        Assert.Same(owner, resolvedCache);
        Assert.Equal(["PATCH:1", "FETCH:fixed"], exchange.Operations);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([0x16], owner.DynamicField(FieldA).Bytes);
    }
}
