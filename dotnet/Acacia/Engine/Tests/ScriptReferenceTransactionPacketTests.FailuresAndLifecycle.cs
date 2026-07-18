using System.Buffers.Binary;
using System.Collections.Immutable;
using System.Text;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;
public sealed partial class ScriptReferenceTransactionPacketTests {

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
}
