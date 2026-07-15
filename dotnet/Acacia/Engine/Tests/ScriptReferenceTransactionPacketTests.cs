using System.Collections.Immutable;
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
    private const ulong OwnerTypeId = 0x100;
    private const ulong OwnerLayoutId = 0x101;

    public void Dispose() => ScriptOwnerCache.EvictAll();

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
        Assert.Throws<InvalidOperationException>(() => sibling.UpdateGraphRevision(2));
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

    private sealed class TransactionExchange : IScriptPacketExchange
    {
        internal const ulong TableOwnerId = 0x500;
        private const ulong TransactionId = 0x600;
        private const ulong DigestLow = 0x700;
        private const ulong DigestHigh = 0x701;
        private readonly uint[] _adoptedLocalIds;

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

        internal ulong FetchEpoch { get; init; } = 100;

        internal ulong PrepareEpoch { get; init; } = 100;

        internal ulong FetchPreparedEpoch { get; init; } = 100;

        internal ulong CommitEpoch { get; init; } = 100;

        internal ulong AbortEpoch { get; init; } = 100;

        internal ScriptPacketFlags PrepareHeaderFlags { get; init; }

        internal int FetchPreparedBytes { get; }

        internal int FetchPreparedCapacity { get; private set; }

        internal uint CommitHandleCount { get; private set; }

        public uint Exchange(Span<byte> packet)
        {
            ScriptPacketHeader request = ScriptPacketWire.ReadHeader(packet);
            OpcodeCounts[request.Opcode] = OpcodeCounts.GetValueOrDefault(request.Opcode) + 1;
            if (ThrowOnOpcode == request.Opcode)
                throw new InvalidOperationException($"injected {request.Opcode} transport trap");
            return request.Opcode switch
            {
                ScriptPacketOpcode.Fetch => WriteFetch(packet, request),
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
            ulong transactionId)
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
                    request.Opcode switch
                    {
                        ScriptPacketOpcode.Fetch => FetchEpoch,
                        ScriptPacketOpcode.Prepare => PrepareEpoch,
                        ScriptPacketOpcode.FetchPrepared => FetchPreparedEpoch,
                        ScriptPacketOpcode.Commit => CommitEpoch,
                        ScriptPacketOpcode.Abort => AbortEpoch,
                        _ => 100,
                    }));
            return (uint)status;
        }
    }
}
