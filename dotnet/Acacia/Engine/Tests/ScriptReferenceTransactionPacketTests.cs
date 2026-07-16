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
public sealed class ScriptReferenceTransactionPacketTests : IDisposable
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

    [Fact]
    public void Malformed_successful_commit_receipt_reconciles_then_raises_fatal()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([1])
        {
            MalformedCommitReceipt = true,
        };
        var transport = new ScriptPacketTransport(exchange);
        TestReference[] nodes = CreateNodes(1);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x205),
                Mutation(0x205, nodes),
                transport));

        Assert.False(exchange.OpcodeCounts.ContainsKey(ScriptPacketOpcode.Abort));
        Assert.True(nodes[0].AcaciaReferenceAttachment.IsAttached);
        Assert.Equal(1, nodes[0].ClearCount);
        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptOwnerCache.ObserveStorageEpoch(99, reset: false));
    }

    [Fact]
    public void Registry_reconciliation_failure_is_fatal_after_all_scratch_is_cleared()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([1]);
        var transport = new ScriptPacketTransport(exchange);
        TestReference[] nodes = CreateNodes(2);
        using IDisposable fault = ScriptReferenceHandleRegistry.PushRegisterFaultForTests(
            () => throw new InvalidOperationException("injected registry failure"));

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x206),
                Mutation(0x206, nodes),
                transport));

        Assert.All(nodes, node => Assert.Equal(1, node.ClearCount));
        Assert.True(nodes[0].AcaciaReferenceAttachment.IsAttached);
        Assert.True(nodes[1].AcaciaReferenceAttachment.IsDetached);
    }

    [Fact]
    public void Mismatched_adoption_binding_aborts_before_commit_and_cleans_observed_attachment()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([1]);
        TestReference[] nodes = CreateNodes(1);
        nodes[0].BindReferenceIdOverride = 0xdead;

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x214),
                Mutation(0x214, nodes),
                new ScriptPacketTransport(exchange)));

        Assert.False(exchange.OpcodeCounts.ContainsKey(ScriptPacketOpcode.Commit));
        Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Abort]);
        Assert.True(nodes[0].AcaciaReferenceAttachment.IsCollected);
        Assert.Equal(0, nodes[0].ClearCount);
    }

    [Fact]
    public void Prepare_transport_trap_leaves_detached_graph_retryable()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([1])
        {
            ThrowOnOpcode = ScriptPacketOpcode.Prepare,
        };
        var transport = new ScriptPacketTransport(exchange);
        TestReference[] nodes = CreateNodes(2);

        ScriptDispatchFatalException error = Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x207),
                Mutation(0x207, nodes),
                transport));

        Assert.Contains("PREPARE", error.Message);
        Assert.All(nodes, node =>
        {
            Assert.True(node.AcaciaReferenceAttachment.IsDetached);
            Assert.Equal(0, node.ClearCount);
        });
    }

    [Fact]
    public void Malformed_prepare_does_not_publish_untrusted_higher_epoch()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([])
        {
            PrepareEpoch = 101,
            MalformedPrepareReceipt = true,
        };

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x20b),
                Mutation(0x20b, CreateNodes(0)),
                new ScriptPacketTransport(exchange)));

        ScriptOwnerCache.ObserveStorageEpoch(100, reset: false);
    }

    [Fact]
    public void Malformed_fetch_prepared_does_not_publish_untrusted_higher_epoch()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([])
        {
            FetchPreparedEpoch = 101,
            MalformedPreparedPlan = true,
        };

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x20c),
                Mutation(0x20c, CreateNodes(0)),
                new ScriptPacketTransport(exchange)));

        ScriptOwnerCache.ObserveStorageEpoch(100, reset: false);
    }

    [Fact]
    public void Successful_abort_observes_epoch_on_definite_commit_failure()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([1])
        {
            CommitStatus = ScriptPacketStatus.IdentityMismatch,
            AbortEpoch = 101,
        };
        TestReference[] nodes = CreateNodes(1);

        Assert.Throws<ScriptPacketException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x20d),
                Mutation(0x20d, nodes),
                new ScriptPacketTransport(exchange)));

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptOwnerCache.ObserveStorageEpoch(100, reset: false));
    }

    [Fact]
    public void Prepare_rejects_created_table_and_no_table_flags_together()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([])
        {
            PrepareFlags = ScriptPrepareReceiptFlags.CreatedTable |
                ScriptPrepareReceiptFlags.NoTable,
        };

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x20e),
                Mutation(0x20e, CreateNodes(0)),
                new ScriptPacketTransport(exchange)));
        Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Abort]);
    }

    [Fact]
    public void Commit_rejects_zero_table_owner_when_adoptions_were_committed()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([1])
        {
            ZeroCommitTableOwner = true,
        };
        TestReference[] nodes = CreateNodes(1);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x20f),
                Mutation(0x20f, nodes),
                new ScriptPacketTransport(exchange)));
        Assert.False(exchange.OpcodeCounts.ContainsKey(ScriptPacketOpcode.Abort));
    }

    [Fact]
    public void Prepare_reset_flag_evicts_same_epoch_sibling_cache()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([])
        {
            PrepareHeaderFlags = ScriptPacketFlags.ResetCaches,
        };
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache sibling = ScriptOwnerCache.For(
            ScriptOwnerKey.ForScript(0x994, 0x995, 0x996, 0x997),
            transport);
        sibling.UpdateGraphRevision(1);

        _ = ScriptReferenceTransaction.Execute(
            Owner(entityBits: 0x210),
            Mutation(0x210, CreateNodes(0)),
            transport);

        Assert.Throws<InvalidOperationException>(() => sibling.UpdateGraphRevision(2));
    }

    [Fact]
    public void Definite_nonfatal_prepare_status_is_preserved_without_abort()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([])
        {
            PrepareStatus = ScriptPacketStatus.LimitExceeded,
        };

        ScriptPacketException error = Assert.Throws<ScriptPacketException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x211),
                Mutation(0x211, CreateNodes(0)),
                new ScriptPacketTransport(exchange)));

        Assert.Equal(ScriptPacketStatus.LimitExceeded, error.Status);
        Assert.False(error.Fatal);
        Assert.False(exchange.OpcodeCounts.ContainsKey(ScriptPacketOpcode.Abort));
    }

    [Fact]
    public void Definite_nonfatal_fetch_prepared_status_is_preserved_after_abort()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([])
        {
            FetchPreparedStatus = ScriptPacketStatus.LimitExceeded,
        };

        ScriptPacketException error = Assert.Throws<ScriptPacketException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x212),
                Mutation(0x212, CreateNodes(0)),
                new ScriptPacketTransport(exchange)));

        Assert.Equal(ScriptPacketStatus.LimitExceeded, error.Status);
        Assert.False(error.Fatal);
        Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Abort]);
    }

    [Fact]
    public void Fatal_commit_status_evicts_all_caches_and_surfaces_dispatch_fatal()
    {
        ScriptOwnerCache.EvictAll();
        var exchange = new TransactionExchange([])
        {
            CommitStatus = ScriptPacketStatus.RevisionConflict,
        };
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache sibling = ScriptOwnerCache.For(
            ScriptOwnerKey.ForScript(0x99a, 0x99b, 0x99c, 0x99d),
            transport);
        sibling.UpdateGraphRevision(1);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptReferenceTransaction.Execute(
                Owner(entityBits: 0x213),
                Mutation(0x213, CreateNodes(0)),
                transport));

        Assert.Throws<InvalidOperationException>(() => sibling.UpdateGraphRevision(2));
        Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Abort]);
    }

    [Fact]
    public void CollisionAndTriggerHandlersInitiateCompleteReferenceTransactions()
    {
        ScriptOwnerCache.EvictAll();
        Events.ClearForTests();
        EventBus<CollisionEvent3D>.Clear();
        EventBus<TriggerEvent3D>.Clear();
        var exchanges = new List<TransactionExchange>();
        ulong entityBits = 0x220;
        var handler = new PhysicsTransactionHandler(() =>
        {
            var exchange = new TransactionExchange([]);
            exchanges.Add(exchange);
            TestReference[] nodes = CreateNodes(1);
            ulong currentEntity = entityBits++;
            ScriptReferenceTransaction.Execute(
                Owner(currentEntity),
                Mutation(currentEntity, nodes),
                new ScriptPacketTransport(exchange));
        });

        Events.SendTo(handler, default(CollisionEvent3D));
        Events.SendTo(handler, default(TriggerEvent3D));
        Events.Swap();

        Assert.Equal(1, handler.CollisionCount);
        Assert.Equal(1, handler.TriggerCount);
        Assert.True(handler.SawCurrent);
        Assert.Equal(2, exchanges.Count);
        Assert.All(exchanges, exchange =>
        {
            Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Prepare]);
            Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.FetchPrepared]);
            Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Commit]);
        });
        Assert.Null(AcaciaScript.Current);

        Events.ClearForTests();
        EventBus<CollisionEvent3D>.Clear();
        EventBus<TriggerEvent3D>.Clear();
        ScriptOwnerCache.EvictAll();
    }

    private static ScriptOwnerKey Owner(ulong entityBits) => new(
        ScriptOwnerKind.Script,
        entityBits,
        OwnerTypeId,
        OwnerLayoutId,
        1,
        0);

    private static TestReference[] CreateNodes(int count) => Enumerable.Range(0, count)
        .Select(index => new TestReference(
            checked(0x300UL + (ulong)index),
            checked(0x400UL + (ulong)index)))
        .ToArray();

    private static TestReference CreateRoutingReference()
    {
        var reference = new TestReference(OwnerTypeId, OwnerLayoutId);
        reference.BindAcaciaReference(
            RoutingEntityBits,
            RoutingTableOwnerId,
            RoutingReferenceId,
            OwnerTypeId,
            OwnerLayoutId);
        return reference;
    }

    private static byte[] DynamicString(string value)
    {
        byte[] text = Encoding.UTF8.GetBytes(value);
        byte[] payload = new byte[sizeof(int) + text.Length];
        BinaryPrimitives.WriteInt32LittleEndian(payload, text.Length);
        text.CopyTo(payload.AsSpan(sizeof(int)));
        return payload;
    }

    private static byte[] IntSequence(params int[] values)
    {
        byte[] payload = new byte[sizeof(int) + values.Length * sizeof(int)];
        BinaryPrimitives.WriteInt32LittleEndian(payload, values.Length);
        for (int index = 0; index < values.Length; index++)
        {
            BinaryPrimitives.WriteInt32LittleEndian(
                payload.AsSpan(sizeof(int) + index * sizeof(int)),
                values[index]);
        }
        return payload;
    }

    private static ScriptReferenceCapturedMutation Mutation(
        ulong entityBits,
        IReadOnlyList<TestReference> nodes)
    {
        var patch = new ScriptReferenceCapturedPatch(
            FieldId,
            "Edge",
            fixedOffset: -1,
            ImmutableArray.Create((byte)0x2a),
            new byte[] { 0x2b });
        ImmutableArray<ScriptReferenceCapturedMutationNode> capturedNodes = nodes
            .Select((node, index) => new ScriptReferenceCapturedMutationNode(
                index + 1,
                node,
                node.AcaciaReferenceTypeId,
                ImmutableArray<byte>.Empty,
                ImmutableArray<ScriptReferenceCapturedMutationField>.Empty))
            .ToImmutableArray();
        return new ScriptReferenceCapturedMutation(
            entityBits,
            requiredTableOwnerId: 0,
            externalTableOwnerId: 0,
            ImmutableArray.Create(patch),
            capturedNodes);
    }

    private sealed class TestReference : IAcaciaReferenceObject
    {
        private ReferenceAttachment _attachment;

        internal TestReference(ulong typeId, ulong layoutId)
        {
            AcaciaReferenceTypeId = typeId;
            AcaciaReferenceLayoutId = layoutId;
        }

        public ulong AcaciaReferenceTypeId { get; }

        public ulong AcaciaReferenceLayoutId { get; }

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        internal int ClearCount { get; private set; }

        internal ulong BindReferenceIdOverride { get; set; }

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
            => throw new NotSupportedException();

        public void ClearAcaciaReferenceScratch() => ClearCount++;

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
            => _attachment = _attachment.Bind(
                entityBits,
                tableOwnerId,
                BindReferenceIdOverride == 0 ? referenceId : BindReferenceIdOverride,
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
                _ => throw new InvalidOperationException(
                    $"Unexpected collection-routing opcode {request.Opcode}."),
            };
        }

        private uint WriteFetch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (query.Owner != RoutingOwner || query.FieldCount != 1 || query.FieldIdsOffset == 0)
                throw new InvalidOperationException("Unexpected collection-routing FETCH owner.");
            uint fieldId = BinaryPrimitives.ReadUInt32LittleEndian(
                packet.Slice(checked((int)query.FieldIdsOffset), sizeof(uint)));
            if (!_fields.TryGetValue(fieldId, out RoutingField? field))
                throw new InvalidOperationException("Unexpected collection-routing FETCH field.");
            Fetches.Add((fieldId, query.Flags));

            int dynamicOffset = ScriptPacketWire.Align8(
                ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize);
            int dataOffset = ScriptPacketWire.Align8(
                dynamicOffset + ScriptPacketWire.DynamicFieldSize);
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
                    checked((uint)ownerName.Length)));
            ScriptPacketWire.WriteDynamicField(
                packet.Slice(dynamicOffset),
                new ScriptDynamicFieldRecord(
                    fieldId,
                    ScriptDynamicEncoding.Opaque,
                    ScriptDynamicFieldFlags.None,
                    field.Revision,
                    checked((uint)dataOffset),
                    checked((uint)field.Bytes.Length)));
            field.Bytes.CopyTo(packet[dataOffset..]);
            ownerName.CopyTo(packet[ownerNameOffset..]);
            return WriteResponse(
                packet,
                request,
                usedBytes,
                ScriptPacketWire.HeaderSize,
                dynamicOffset,
                usedBytes - dynamicOffset);
        }

        private uint WritePatch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptPatchOwnerRecord owner = ScriptPacketWire.ReadPatchOwner(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (owner.Owner != RoutingOwner || owner.PatchCount != 1 ||
                owner.ExpectedOwnerRevision != _ownerRevision)
            {
                throw new InvalidOperationException("Unexpected collection-routing PATCH owner.");
            }
            ScriptMutationPatchRecord patch = ScriptPacketWire.ReadMutationPatch(
                packet.Slice(checked((int)owner.PatchesOffset)));
            if (!_fields.TryGetValue(patch.FieldId, out RoutingField? field) ||
                patch.ExpectedFieldRevision != field.Revision ||
                patch.Flags != ScriptMutationPatchFlags.None)
            {
                throw new InvalidOperationException("Unexpected collection-routing PATCH field.");
            }

            byte[] replacement = packet.Slice(
                checked((int)patch.ValueOffset),
                checked((int)patch.ValueLength)).ToArray();
            if (!field.Bytes.AsSpan().SequenceEqual(replacement))
            {
                field = field with
                {
                    Bytes = replacement,
                    Revision = checked(field.Revision + 1),
                };
                _fields[patch.FieldId] = field;
                _ownerRevision = checked(_ownerRevision + 1);
                _storageEpoch = checked(_storageEpoch + 1);
            }
            PatchedFieldIds.Add(patch.FieldId);

            int resultsOffset = ScriptPacketWire.HeaderSize +
                ScriptPacketWire.OwnerRevisionSize;
            int usedBytes = resultsOffset + ScriptPacketWire.PatchResultSize;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerRevision(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerRevisionRecord(
                    RoutingOwner,
                    _ownerRevision,
                    31,
                    32,
                    checked((uint)resultsOffset),
                    1));
            ScriptPacketWire.WritePatchResult(
                packet.Slice(resultsOffset),
                new ScriptPatchResultRecord(patch.FieldId, field.Revision));
            return WriteResponse(
                packet,
                request,
                usedBytes,
                ScriptPacketWire.HeaderSize,
                resultsOffset,
                ScriptPacketWire.PatchResultSize);
        }

        private uint WriteResponse(
            Span<byte> packet,
            ScriptPacketHeader request,
            int usedBytes,
            int recordsOffset,
            int payloadOffset,
            int payloadLength)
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
                    _storageEpoch));
            return (uint)ScriptPacketStatus.Ok;
        }

        private sealed record RoutingField(byte[] Bytes, ulong Revision);
    }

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
                ScriptPacketWire.HeaderSize +
                ScriptPacketWire.PreparedPlanSize +
                adoptedLocalIds.Length * ScriptPacketWire.AdoptionIdentitySize);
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
                ScriptPacketOpcode.Abort => WriteHeaderOnly(
                    packet,
                    request,
                    ScriptPacketStatus.Ok,
                    TransactionId),
                _ => throw new InvalidOperationException($"Unexpected opcode {request.Opcode}."),
            };
        }

        private static bool IsBoundaryFetch(ReadOnlySpan<byte> packet)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(
                packet.Slice(ScriptPacketWire.HeaderSize));
            return query.Owner == BoundaryOwner;
        }

        private uint WriteBoundaryFetch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (query.Owner != BoundaryOwner || query.FieldCount != 1)
                throw new InvalidOperationException("Unexpected boundary FETCH request.");
            uint fieldId = System.Buffers.Binary.BinaryPrimitives.ReadUInt32LittleEndian(
                packet.Slice(checked((int)query.FieldIdsOffset), sizeof(uint)));
            if (fieldId != BoundaryFieldId)
                throw new InvalidOperationException("Unexpected boundary FETCH field.");

            int dynamicOffset = ScriptPacketWire.Align8(
                ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize);
            int dataOffset = ScriptPacketWire.Align8(
                dynamicOffset + ScriptPacketWire.DynamicFieldSize);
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
                    checked((uint)ownerName.Length)));
            ScriptPacketWire.WriteDynamicField(
                packet.Slice(dynamicOffset),
                new ScriptDynamicFieldRecord(
                    BoundaryFieldId,
                    ScriptDynamicEncoding.Opaque,
                    ScriptDynamicFieldFlags.None,
                    _boundaryFieldRevision,
                    checked((uint)dataOffset),
                    checked((uint)_boundaryBytes.Length)));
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
                storageEpoch: _boundaryStorageEpoch);
        }

        private uint WriteBoundaryPatch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptPatchOwnerRecord owner = ScriptPacketWire.ReadPatchOwner(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (owner.Owner != BoundaryOwner || owner.PatchCount != 1 ||
                owner.ExpectedOwnerRevision != _boundaryOwnerRevision)
            {
                throw new InvalidOperationException("Unexpected boundary PATCH owner.");
            }
            ScriptMutationPatchRecord mutation = ScriptPacketWire.ReadMutationPatch(
                packet.Slice(checked((int)owner.PatchesOffset)));
            if (mutation.FieldId != BoundaryFieldId ||
                mutation.ExpectedFieldRevision != _boundaryFieldRevision ||
                mutation.Flags != ScriptMutationPatchFlags.None)
            {
                throw new InvalidOperationException("Unexpected boundary PATCH field.");
            }

            BoundaryPatchCount++;
            if (RejectNextBoundaryPatch)
            {
                RejectNextBoundaryPatch = false;
                return WriteHeaderOnly(
                    packet,
                    request,
                    ScriptPacketStatus.RevisionConflict,
                    transactionId: 0);
            }

            byte[] value = packet.Slice(
                checked((int)mutation.ValueOffset),
                checked((int)mutation.ValueLength)).ToArray();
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
                    1));
            ScriptPacketWire.WritePatchResult(
                packet.Slice(resultsOffset),
                new ScriptPatchResultRecord(BoundaryFieldId, _boundaryFieldRevision));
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
                storageEpoch: _boundaryStorageEpoch);
        }

        private uint WriteFetch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(
                packet.Slice(ScriptPacketWire.HeaderSize));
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
                    checked((uint)ownerName.Length)));
            ScriptPacketWire.WriteDynamicField(
                packet.Slice(dynamicOffset),
                new ScriptDynamicFieldRecord(
                    FieldId,
                    ScriptDynamicEncoding.Opaque,
                    ScriptDynamicFieldFlags.None,
                    13,
                    dataOffset,
                    1));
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
                transactionId: 0);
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
                    11));
            return WriteResponseHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                0,
                0,
                TransactionId);
        }

        private uint WritePrepared(Span<byte> packet, ScriptPacketHeader request)
        {
            if (FetchPreparedStatus != ScriptPacketStatus.Ok)
                return WriteHeaderOnly(packet, request, FetchPreparedStatus, TransactionId);
            FetchPreparedCapacity = packet.Length;
            packet[..FetchPreparedBytes].Clear();
            uint adoptionOffset = _adoptedLocalIds.Length == 0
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
                    0));
            for (int index = 0; index < _adoptedLocalIds.Length; index++)
            {
                uint localId = _adoptedLocalIds[index];
                ScriptPacketWire.WriteAdoptionIdentity(
                    packet.Slice(
                        checked((int)adoptionOffset) +
                        index * ScriptPacketWire.AdoptionIdentitySize),
                    new ScriptAdoptionIdentityRecord(
                        localId,
                        TableOwnerId,
                        checked(0x800UL + localId),
                        checked(0x2ffUL + localId),
                        checked(0x3ffUL + localId)));
            }
            int payloadOffset = _adoptedLocalIds.Length == 0 ? 0 : checked((int)adoptionOffset);
            int payloadLength = _adoptedLocalIds.Length == 0
                ? 0
                : FetchPreparedBytes - payloadOffset;
            return WriteResponseHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                FetchPreparedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                payloadOffset,
                payloadLength,
                TransactionId);
        }

        private uint WriteCommit(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptCommitBodyRecord body = ScriptPacketWire.ReadCommitBody(
                packet.Slice(ScriptPacketWire.HeaderSize));
            CommitHandleCount = body.HandleCount;
            if (CommitStatus != ScriptPacketStatus.Ok)
                return WriteHeaderOnly(packet, request, CommitStatus, TransactionId);
            _boundaryStorageEpoch = CommitEpoch;
            const int usedBytes = ScriptPacketWire.HeaderSize + ScriptPacketWire.CommitReceiptSize;
            packet[..usedBytes].Clear();
            ulong tableOwnerId = _adoptedLocalIds.Length == 0 || ZeroCommitTableOwner
                ? 0
                : TableOwnerId;
            ulong terminal = ScriptTransactionDigests.Terminal(
                new ScriptDigest128(DigestLow, DigestHigh),
                20,
                21,
                22,
                tableOwnerId,
                checked((uint)_adoptedLocalIds.Length),
                0);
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
                    terminal));
            return WriteResponseHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                0,
                0,
                TransactionId);
        }

        private uint WriteHeaderOnly(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptPacketStatus status,
            ulong transactionId)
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
                transactionId);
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
            ulong? storageEpoch = null)
        {
            bool fatal = status is ScriptPacketStatus.RevisionConflict or
                ScriptPacketStatus.AccessViolation or ScriptPacketStatus.Internal or
                ScriptPacketStatus.FatalManaged;
            ScriptPacketWire.WriteHeader(
                packet,
                new ScriptPacketHeader(
                    request.Opcode,
                    ScriptPacketFlags.Response |
                        (fatal ? ScriptPacketFlags.Fatal : ScriptPacketFlags.None) |
                        (request.Opcode == ScriptPacketOpcode.Prepare
                            ? PrepareHeaderFlags
                            : ScriptPacketFlags.None),
                    status,
                    checked((uint)usedBytes),
                    checked((uint)usedBytes),
                    checked((uint)recordCount),
                    checked((uint)recordsOffset),
                    checked((uint)payloadOffset),
                    checked((uint)payloadLength),
                    request.RequestId,
                    transactionId,
                    storageEpoch ?? (request.Opcode switch
                    {
                        ScriptPacketOpcode.Fetch => FetchEpoch,
                        ScriptPacketOpcode.Prepare => PrepareEpoch,
                        ScriptPacketOpcode.FetchPrepared => FetchPreparedEpoch,
                        ScriptPacketOpcode.Commit => CommitEpoch,
                        ScriptPacketOpcode.Abort => AbortEpoch,
                        ScriptPacketOpcode.PatchNonReference => _boundaryStorageEpoch,
                        _ => 100,
                    })));
            return (uint)status;
        }
    }
}
