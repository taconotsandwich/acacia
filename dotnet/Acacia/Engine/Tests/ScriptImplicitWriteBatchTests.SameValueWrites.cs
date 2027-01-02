using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class ScriptImplicitWriteBatchTests
{
    [Fact]
    public void SameValueDynamicWriteSendsNoPatchAndAllocatesNoBatch()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        ScriptCachedDynamicField field = owner.DynamicField(FieldA);
        ulong version = field.ManagedVersion;
        exchange.Operations.Clear();
        bool allocated = true;
        bool pending = true;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("same-value-dynamic", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x10]);
            allocated = ScriptOwnerCache.ImplicitWriteBatchAllocatedForTests;
            pending = field.HasPending;
        });

        Assert.Null(fatal);
        Assert.False(allocated);
        Assert.False(pending);
        Assert.False(ScriptOwnerCache.ImplicitWriteBatchAllocatedForTests);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Empty(exchange.Operations);
        // The set still restamps the field, so live enumerators see it.
        Assert.NotEqual(version, field.ManagedVersion);
        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);
    }

    [Fact]
    public void SameValueFixedWriteSendsNoPatch()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.ReadFixedBytes(FixedReferenceField, 0, sizeof(ulong));
        exchange.Operations.Clear();
        bool allocated = true;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("same-value-fixed", 1, () =>
        {
            owner.WriteFixedBytes(FixedReferenceField, SecondFixedOffset, [0, 0]);
            allocated = ScriptOwnerCache.ImplicitWriteBatchAllocatedForTests;
        });

        Assert.Null(fatal);
        Assert.False(allocated);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Empty(exchange.Operations);
        Assert.Equal(
            new byte[] { 0x10, 0, 0, 0, 0, 0, 0, 0 },
            owner.ReadFixedBytes(FixedReferenceField, 0, sizeof(ulong)).ToArray()
        );
    }

    [Fact]
    public void WriteBackToCommittedValueWithinCallbackStillPatches()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        byte[]? observed = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("write-back", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x11]);
            owner.WriteDynamic(FieldA, [0x10]);
            observed = owner.DynamicField(FieldA).Bytes.ToArray();
        });

        Assert.Null(fatal);
        Assert.Equal([0x10], observed);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([FieldA], exchange.PatchedFieldIds.Single());
        Assert.Equal(["PATCH:1"], exchange.Operations);
        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);
    }

    // 0x16 repeats the staged value; 0x10 repeats the replacement's committed value.
    [Theory]
    [InlineData((byte)0x16)]
    [InlineData((byte)0x10)]
    public void SameValueWriteAfterBoundaryResetRestagesReplacementCache(byte value)
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache owner = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextFetch = true;
        ScriptOwnerCache? replacement = null;
        byte[]? observed = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("same-value-reset", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            _ = owner.DynamicField(FieldB);
            replacement = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
            replacement.WriteDynamic(FieldA, [value]);
            observed = replacement.DynamicField(FieldA).Bytes.ToArray();
        });

        Assert.Null(fatal);
        Assert.NotNull(replacement);
        Assert.NotSame(owner, replacement);
        Assert.NotNull(observed);
        Assert.Equal([value], observed);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([FieldA], exchange.PatchedFieldIds.Single());
        Assert.Equal(["FETCH:2", "FETCH:1", "PATCH:1"], exchange.Operations);
        ScriptOwnerCache refreshed = ScriptOwnerCache.For(
            ImplicitBatchExchange.Owner,
            new ScriptPacketTransport(exchange)
        );
        Assert.Equal([value], refreshed.DynamicField(FieldA).Bytes);
    }

    [Fact]
    public void SameValueWriteStillRejectsRevisionDisagreement()
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange);
        ScriptOwnerCache owner = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();
        exchange.ResetCachesOnNextFetch = true;
        exchange.MutateOwnerOnResetFetch = true;
        ScriptOwnerCache? replacement = null;
        InvalidOperationException? rejection = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("same-value-revision-change", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x16]);
            _ = owner.DynamicField(FieldB);
            replacement = ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport);
            try
            {
                replacement.WriteDynamic(FieldB, [0x22]);
            }
            catch (InvalidOperationException error)
            {
                rejection = error;
                throw;
            }
        });

        Assert.Null(fatal);
        Assert.NotNull(replacement);
        Assert.NotNull(rejection);
        Assert.Contains("expected owner revision", rejection.Message);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Equal(["FETCH:2"], exchange.Operations);
        Assert.Equal([0x10], replacement.DynamicField(FieldA).Bytes);
        Assert.Equal([0x22], replacement.DynamicField(FieldB).Bytes);
    }

    [Fact]
    public void MixedWritesPatchOnlyChangedFields()
    {
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateOwner();
        _ = owner.DynamicField(FieldA);
        _ = owner.DynamicField(FieldB);
        _ = owner.ReadFixedBytes(FixedReferenceField, 0, sizeof(ulong));
        exchange.Operations.Clear();
        ulong? stagedVersion = null;
        ulong? restagedVersion = null;

        Exception? fatal = ScriptBridge.GuardForDispatchPacket("mixed-writes", 1, () =>
        {
            owner.WriteDynamic(FieldA, [0x10]);
            owner.WriteDynamic(FieldB, [0x21]);
            stagedVersion = owner.DynamicField(FieldB).ManagedVersion;
            owner.WriteDynamic(FieldB, [0x21]);
            restagedVersion = owner.DynamicField(FieldB).ManagedVersion;
            owner.WriteFixedBytes(FixedReferenceField, SecondFixedOffset, [0, 0]);
        });

        Assert.Null(fatal);
        Assert.NotNull(stagedVersion);
        Assert.NotEqual(stagedVersion, restagedVersion);
        Assert.Equal(1, exchange.PatchCount);
        Assert.Equal([FieldB], exchange.PatchedFieldIds.Single());
        Assert.Equal(["PATCH:2"], exchange.Operations);
        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);
        Assert.Equal([0x21], owner.DynamicField(FieldB).Bytes);
    }
}
