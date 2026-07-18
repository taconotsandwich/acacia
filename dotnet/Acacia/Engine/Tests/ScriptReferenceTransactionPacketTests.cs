using System.Buffers.Binary;
using System.Collections.Immutable;
using System.Text;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class ScriptPacketDataPlaneCollection
{
    public const string Name = "Script packet data plane";
}

internal sealed partial class PhysicsTransactionHandler : AcaciaScript,
    IHandle<CollisionEvent3D>,
    IHandle<TriggerEvent3D>
{
    private readonly Action _execute = static () => { };

    internal PhysicsTransactionHandler()
    {
    }

    internal PhysicsTransactionHandler(Action execute)
    {
        _execute = execute;
    }

    internal int CollisionCount { get; private set; }

    internal int TriggerCount { get; private set; }

    internal bool SawCurrent { get; private set; }

    public void Handle(CollisionEvent3D value)
    {
        CollisionCount++;
        SawCurrent |= ReferenceEquals(AcaciaScript.Current, this);
        _execute();
    }

    public void Handle(TriggerEvent3D value)
    {
        TriggerCount++;
        SawCurrent |= ReferenceEquals(AcaciaScript.Current, this);
        _execute();
    }
}

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed partial class ScriptReferenceTransactionPacketTests : IDisposable
{
    private const uint FieldId = 7;
    private const uint BoundaryFieldId = 8;
    private const uint RoutingStringFieldId = 21;
    private const uint RoutingListFieldId = 22;
    private const uint RoutingRidFieldId = 23;
    private const ulong OwnerTypeId = 0x100;
    private const ulong OwnerLayoutId = 0x101;
    private const ulong RoutingEntityBits = 0x190;
    private const ulong RoutingTableOwnerId = 0x191;
    private const ulong RoutingReferenceId = 0x20;
    private static readonly ScriptOwnerKey BoundaryOwner =
        ScriptOwnerKey.ForScript(0x180, 0x181, 0x182, 0x183);
    private static readonly ScriptOwnerKey RoutingOwner = new(
        ScriptOwnerKind.Reference,
        RoutingEntityBits,
        OwnerTypeId,
        OwnerLayoutId,
        RoutingTableOwnerId,
        RoutingReferenceId);

    public void Dispose()
    {
        ScriptReferenceHandleRegistry.ReleaseAllForAdministrativeExit();
        ScriptOwnerCache.EvictAll();
    }

    [Fact]
    public void Prepared_adoption_subset_binds_only_returned_nodes_and_clears_all_scratch()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([2]);
        var transport = new ScriptPacketTransport(exchange);
        TestReference[] nodes = CreateNodes(3);

        ulong tableOwnerId = ScriptReferenceTransaction.Execute(
            Owner(entityBits: 0x201),
            Mutation(0x201, nodes),
            transport);

        Assert.Equal(TransactionExchange.TableOwnerId, tableOwnerId);
        Assert.True(nodes[0].AcaciaReferenceAttachment.IsDetached);
        Assert.True(nodes[1].AcaciaReferenceAttachment.IsAttached);
        Assert.True(nodes[2].AcaciaReferenceAttachment.IsDetached);
        Assert.All(nodes, node => Assert.Equal(1, node.ClearCount));
        Assert.Equal(4, transport.CrossingCount);
        Assert.Equal(exchange.FetchPreparedBytes, exchange.FetchPreparedCapacity);
        Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.FetchPrepared]);
    }

    [Fact]
    public void All_dropped_adoptions_commit_without_handles_and_clear_detached_scratch()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([]);
        var transport = new ScriptPacketTransport(exchange);
        TestReference[] nodes = CreateNodes(2);

        ulong tableOwnerId = ScriptReferenceTransaction.Execute(
            Owner(entityBits: 0x202),
            Mutation(0x202, nodes),
            transport);

        Assert.Equal(0UL, tableOwnerId);
        Assert.All(nodes, node =>
        {
            Assert.True(node.AcaciaReferenceAttachment.IsDetached);
            Assert.Equal(1, node.ClearCount);
        });
        Assert.Equal(0U, exchange.CommitHandleCount);
    }

    [Fact]
    public void Successful_commit_preserves_epoch_for_later_regression_detection()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([]);
        var transport = new ScriptPacketTransport(exchange);

        _ = ScriptReferenceTransaction.Execute(
            Owner(entityBits: 0x20a),
            Mutation(0x20a, CreateNodes(0)),
            transport);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptOwnerCache.ObserveStorageEpoch(99, reset: false));
    }

    [Fact]
    public void Callback_transaction_flushes_prior_writes_and_batches_later_writes_on_fresh_cache()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([])
        {
            FetchEpoch = 101,
            PrepareEpoch = 101,
            FetchPreparedEpoch = 101,
            CommitEpoch = 102,
        };
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache original = ScriptOwnerCache.For(BoundaryOwner, transport);
        ScriptOwnerCache? refreshed = null;
        int patchesBeforeTransaction = -1;
        int patchesAfterTransaction = -1;
        int patchesAfterLaterWrite = -1;
        bool cacheWasRefreshed = false;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket(
            "reference-boundary",
            1,
            () =>
            {
                original.WriteDynamic(BoundaryFieldId, [0x31]);
                patchesBeforeTransaction = exchange.BoundaryPatchCount;

                _ = ScriptReferenceTransaction.Execute(
                    Owner(entityBits: 0x20f0),
                    Mutation(0x20f0, CreateNodes(0)),
                    transport);

                patchesAfterTransaction = exchange.BoundaryPatchCount;
                refreshed = ScriptOwnerCache.For(BoundaryOwner, transport);
                cacheWasRefreshed = !ReferenceEquals(original, refreshed);
                refreshed.WriteDynamic(BoundaryFieldId, [0x32]);
                patchesAfterLaterWrite = exchange.BoundaryPatchCount;
            });

        Assert.Null(fatal);
        Assert.Equal(0, patchesBeforeTransaction);
        Assert.Equal(1, patchesAfterTransaction);
        Assert.True(cacheWasRefreshed);
        Assert.Equal(1, patchesAfterLaterWrite);
        Assert.Equal(2, exchange.BoundaryPatchCount);
        Assert.NotNull(refreshed);
        Assert.Equal([0x32], refreshed.DynamicField(BoundaryFieldId).Bytes);
        Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Prepare]);
        Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.FetchPrepared]);
        Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Commit]);
    }

    [Fact]
    public void Callback_transaction_does_not_start_when_prior_write_boundary_fails()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([])
        {
            RejectNextBoundaryPatch = true,
            FetchEpoch = 101,
            PrepareEpoch = 101,
            FetchPreparedEpoch = 101,
            CommitEpoch = 102,
        };
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache owner = ScriptOwnerCache.For(BoundaryOwner, transport);

        ScriptPacketException fatal = Assert.IsType<ScriptPacketException>(
            ScriptBridge.GuardForDispatchPacket(
                "reference-boundary-failure",
                1,
                () =>
                {
                    owner.WriteDynamic(BoundaryFieldId, [0x31]);
                    _ = ScriptReferenceTransaction.Execute(
                        Owner(entityBits: 0x20f1),
                        Mutation(0x20f1, CreateNodes(0)),
                        transport);
                }));

        Assert.Equal(ScriptPacketStatus.RevisionConflict, fatal.Status);
        Assert.True(fatal.Fatal);
        Assert.Equal(1, exchange.BoundaryPatchCount);
        Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Fetch]);
        Assert.False(exchange.OpcodeCounts.ContainsKey(ScriptPacketOpcode.Prepare));
        Assert.False(exchange.OpcodeCounts.ContainsKey(ScriptPacketOpcode.FetchPrepared));
        Assert.False(exchange.OpcodeCounts.ContainsKey(ScriptPacketOpcode.Commit));
    }

    [Fact]
    public void ReferenceObjectDynamicRoutingUsesPatchForValuesAndMutationForRids()
    {
        ScriptThread.MarkCurrent();
        ScriptOwnerCache.EvictAll();
        var exchange = new CollectionRoutingExchange();
        var transport = new ScriptPacketTransport(exchange);
        using IDisposable shared = ScriptPacketTransport.PushSharedForTests(transport);
        TestReference reference = CreateRoutingReference();

        ScriptReferenceRuntime.WriteReferenceObjectDynamicString(
            reference,
            RoutingStringFieldId,
            "Text",
            "after");
        ScriptReferenceRuntime.WriteWholeReferenceObjectList(
            reference,
            RoutingListFieldId,
            "Values",
            new List<int> { 3, 4, 5 },
            elementTag: 1,
            encodeElement: null,
            decodeElement: null);

        ScriptReferenceCapturedMutation? ridMutation = null;
        ScriptReferenceCollectionStorageBackend ridBackend =
            ScriptReferenceCollectionStorageBackend.ForTests(
                reference,
                mutation =>
                {
                    ridMutation = mutation;
                    return RoutingTableOwnerId;
                });
        ridBackend.ReplaceWholeReferenceArray<TestReference>(
            RoutingRidFieldId,
            "Edges",
            values: null);

        Assert.Equal(
            new uint[] { RoutingStringFieldId, RoutingListFieldId },
            exchange.PatchedFieldIds);
        Assert.All(
            exchange.Fetches.Where(fetch => fetch.FieldId != RoutingRidFieldId),
            fetch => Assert.Equal(ScriptFetchFlags.None, fetch.Flags));
        Assert.Contains(
            exchange.Fetches,
            fetch => fetch.FieldId == RoutingRidFieldId &&
                fetch.Flags == ScriptFetchFlags.ResolveReferences);
        Assert.Equal(DynamicString("after"), exchange.FieldBytes(RoutingStringFieldId));
        Assert.Equal(IntSequence(3, 4, 5), exchange.FieldBytes(RoutingListFieldId));

        Assert.NotNull(ridMutation);
        Assert.Equal(RoutingTableOwnerId, ridMutation.RequiredTableOwnerId);
        Assert.Empty(ridMutation.Nodes);
        ScriptReferenceCapturedPatch ridPatch = Assert.Single(ridMutation.Patches);
        Assert.Equal(RoutingRidFieldId, ridPatch.FieldId);
        Assert.Equal(IntSequence(), ridPatch.ExpectedPrevious.ToArray());
        Assert.Equal(
            new byte[] { 0xff, 0xff, 0xff, 0xff },
            ridPatch.DetachedReplacement.ToArray());
        Assert.False(exchange.OpcodeCounts.ContainsKey(ScriptPacketOpcode.Prepare));
    }

    [Fact]
    public void ReferenceObjectNonRidEnumeratorInvalidatesBeforeCallbackPatchCommit()
    {
        ScriptThread.MarkCurrent();
        ScriptOwnerCache.EvictAll();
        var exchange = new CollectionRoutingExchange();
        var transport = new ScriptPacketTransport(exchange);
        using IDisposable shared = ScriptPacketTransport.PushSharedForTests(transport);
        TestReference reference = CreateRoutingReference();
        AcaciaScriptList<int> view = ScriptReferenceRuntime.CreateReferenceObjectListView<int>(
            reference,
            RoutingListFieldId,
            "Values",
            elementTag: 1,
            encodeElement: null,
            decodeElement: null,
            managedScratch: null);
        AcaciaScriptList<int>.Enumerator enumerator = view.GetEnumerator();
        int patchesBeforeCallbackCommit = -1;
        bool invalidatedBeforeCallbackCommit = false;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket(
            "reference-object-list-version",
            1,
            () =>
            {
                view.Add(9);
                patchesBeforeCallbackCommit = exchange.PatchedFieldIds.Count;
                _ = Assert.Throws<InvalidOperationException>(() => enumerator.MoveNext());
                invalidatedBeforeCallbackCommit = true;
            });

        Assert.Null(fatal);
        Assert.True(invalidatedBeforeCallbackCommit);
        Assert.Equal(0, patchesBeforeCallbackCommit);
        Assert.Equal(new uint[] { RoutingListFieldId }, exchange.PatchedFieldIds);
        Assert.Equal(IntSequence(1, 2, 9), exchange.FieldBytes(RoutingListFieldId));
    }

    [Fact]
    public void Definite_commit_error_aborts_and_releases_proposed_handles()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([1])
        {
            CommitStatus = ScriptPacketStatus.IdentityMismatch,
        };
        var transport = new ScriptPacketTransport(exchange);
        TestReference[] nodes = CreateNodes(2);

        ScriptPacketException error = Assert.Throws<ScriptPacketException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x203),
                Mutation(0x203, nodes),
                transport));

        Assert.Equal(ScriptPacketStatus.IdentityMismatch, error.Status);
        Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Abort]);
        Assert.True(nodes[0].AcaciaReferenceAttachment.IsCollected);
        Assert.True(nodes[1].AcaciaReferenceAttachment.IsDetached);
        Assert.All(nodes, node => Assert.Equal(0, node.ClearCount));
    }

    [Fact]
    public void Commit_transport_trap_is_ambiguous_fatal_and_never_aborts_or_frees()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([1])
        {
            ThrowOnOpcode = ScriptPacketOpcode.Commit,
        };
        var transport = new ScriptPacketTransport(exchange);
        TestReference[] nodes = CreateNodes(1);
        ScriptOwnerCache sibling = ScriptOwnerCache.For(
            ScriptOwnerKey.ForScript(0x991, 0x992, 0x993, 0x994),
            transport);
        sibling.UpdateGraphRevision(1);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x204),
                Mutation(0x204, nodes),
                transport));

        Assert.False(exchange.OpcodeCounts.ContainsKey(ScriptPacketOpcode.Abort));
        Assert.True(nodes[0].AcaciaReferenceAttachment.IsAttached);
        Assert.Equal(0, nodes[0].ClearCount);
        Assert.Equal(1, ScriptReferenceHandleRegistry.TrackedHandleCountForTests);
        Assert.Throws<InvalidOperationException>(() => sibling.UpdateGraphRevision(2));

        ScriptReferenceHandleRegistry.ReleaseAllForAdministrativeExit();

        Assert.Equal(0, ScriptReferenceHandleRegistry.TrackedHandleCountForTests);
        Assert.True(nodes[0].AcaciaReferenceAttachment.IsAttached);
        Assert.Equal(0, nodes[0].ClearCount);
    }
}
