using System.Buffers.Binary;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;
public sealed partial class ScriptImplicitWriteBatchTests {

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
}
