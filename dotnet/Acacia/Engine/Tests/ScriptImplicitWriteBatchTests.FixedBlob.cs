using System.Buffers.Binary;
using System.Runtime.InteropServices;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class ScriptImplicitWriteBatchTests
{
    private const ulong BlobInitialValue = 0x10;

    [Fact]
    public void BlobOwnerReadsAndWritesFixedFieldsInPlaceWithoutPackets()
    {
        using var host = new FakeFixedBlobHost();
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateBlobOwner(host);

        Assert.True(owner.UsesFixedBlob);
        Assert.Equal(BlobInitialValue, ReadBlobField(owner));
        Assert.Null(ScriptBridge.GuardForDispatchPacket("write", 1, () =>
        {
            owner.WriteFixed(FixedField, 0, sizeof(ulong), 0x55UL);
            owner.WriteFixed(FixedField, 0, sizeof(ulong), 0x56UL);
            Assert.Equal(0x56UL, ReadBlobField(owner));
            Assert.Empty(host.Publishes);
        }));

        Assert.Equal(0x56UL, host.Value);
        Assert.Empty(exchange.Operations);
        Assert.Equal(0, exchange.PatchCount);
        Assert.Equal(1, host.LookupCount);
        Assert.Equal(PublishRecord(FixedField), Assert.Single(host.Publishes));
    }

    [Fact]
    public void SameValueBlobWritePublishesNothing()
    {
        using var host = new FakeFixedBlobHost();
        (ScriptOwnerCache owner, _) = CreateBlobOwner(host);

        Assert.Null(ScriptBridge.GuardForDispatchPacket("same", 1, () =>
            owner.WriteFixed(FixedField, 0, sizeof(ulong), BlobInitialValue)));
        owner.WriteFixed(FixedField, 0, sizeof(ulong), BlobInitialValue);

        Assert.Empty(host.Publishes);
    }

    [Fact]
    public void BlobWriteOutsideACallbackPublishesImmediately()
    {
        using var host = new FakeFixedBlobHost();
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateBlobOwner(host);

        owner.WriteFixed(FixedField, 0, sizeof(ulong), 0x55UL);

        Assert.Equal(0x55UL, host.Value);
        Assert.Equal(PublishRecord(FixedField), Assert.Single(host.Publishes));
        Assert.Equal(0, exchange.PatchCount);
    }

    [Fact]
    public void ContainedCallbackExceptionRestoresBlobWritesAndPublishesNothing()
    {
        using var host = new FakeFixedBlobHost();
        (ScriptOwnerCache owner, _) = CreateBlobOwner(host);

        Assert.Null(ScriptBridge.GuardForDispatchPacket("rollback", 1, () =>
        {
            owner.WriteFixed(FixedField, 0, sizeof(ulong), 0x55UL);
            owner.WriteFixed(FixedField, 0, sizeof(ulong), 0x66UL);
            throw new InvalidOperationException("callback failed");
        }));

        Assert.Equal(BlobInitialValue, host.Value);
        Assert.Empty(host.Publishes);

        Assert.Null(ScriptBridge.GuardForDispatchPacket("next", 1, () =>
            owner.WriteFixed(FixedField, 0, sizeof(ulong), 0x77UL)));
        Assert.Equal(0x77UL, host.Value);
        Assert.Equal(PublishRecord(FixedField), Assert.Single(host.Publishes));
    }

    [Fact]
    public void RejectedDynamicCommitRestoresBlobWritesOfTheSameCallback()
    {
        using var host = new FakeFixedBlobHost();
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateBlobOwner(host);
        _ = owner.DynamicField(FieldA);
        exchange.RejectNextPatch = true;

        ScriptPacketException fatal = Assert.IsType<ScriptPacketException>(
            ScriptBridge.GuardForDispatchPacket("conflict", 1, () =>
            {
                owner.WriteDynamic(FieldA, [0x14]);
                owner.WriteFixed(FixedField, 0, sizeof(ulong), 0x55UL);
            }));

        Assert.Equal(ScriptPacketStatus.RevisionConflict, fatal.Status);
        Assert.Equal(BlobInitialValue, host.Value);
        Assert.Empty(host.Publishes);
    }

    [Fact]
    public void WriteBatchPatchesDynamicFieldsAndWritesFixedFieldsInPlace()
    {
        using var host = new FakeFixedBlobHost();
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateBlobOwner(host);
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();

        owner.WriteBatch(
        [
            new ScriptBatchFieldWrite(FixedField, 0, EncodeBlobValue(0x55)),
            new ScriptBatchFieldWrite(FieldA, -1, new byte[] { 0x11 }),
        ]);

        Assert.Equal(["FETCH:1", "PATCH:1"], exchange.Operations);
        Assert.Equal(0x55UL, host.Value);
        Assert.Equal([0x11], owner.DynamicField(FieldA).Bytes);
        Assert.Equal(PublishRecord(FixedField), Assert.Single(host.Publishes));
    }

    [Fact]
    public void WriteBatchWithAnOutOfRangeFixedFieldWritesNothing()
    {
        using var host = new FakeFixedBlobHost();
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateBlobOwner(host);
        _ = owner.DynamicField(FieldA);
        exchange.Operations.Clear();

        Assert.Throws<ArgumentOutOfRangeException>(() => owner.WriteBatch(
        [
            new ScriptBatchFieldWrite(FieldA, -1, new byte[] { 0x11 }),
            new ScriptBatchFieldWrite(FixedField, 1, EncodeBlobValue(0x55)),
        ]));

        Assert.Empty(exchange.Operations);
        Assert.Equal(BlobInitialValue, host.Value);
        Assert.Equal([0x10], owner.DynamicField(FieldA).Bytes);
        Assert.Empty(host.Publishes);
    }

    [Fact]
    public void PublishDeferralPublishesEveryCallbackOnceAtTheOutermostEnd()
    {
        using var host = new FakeFixedBlobHost();
        (ScriptOwnerCache owner, _) = CreateBlobOwner(host);

        ScriptOwnerCache.BeginFixedFieldPublishDeferral();
        try
        {
            ScriptOwnerCache.BeginFixedFieldPublishDeferral();
            try
            {
                Assert.Null(ScriptBridge.GuardForDispatchPacket("first", 1, () =>
                    owner.WriteFixed(FixedField, 0, sizeof(ulong), 0x55UL)));
            }
            finally
            {
                ScriptOwnerCache.EndFixedFieldPublishDeferral();
            }
            Assert.Null(ScriptBridge.GuardForDispatchPacket("second", 1, () =>
                owner.WriteFixed(FixedField, 0, sizeof(ulong), 0x66UL)));
            Assert.Empty(host.Publishes);
        }
        finally
        {
            ScriptOwnerCache.EndFixedFieldPublishDeferral();
        }

        Assert.Equal(
            [.. PublishRecord(FixedField), .. PublishRecord(FixedField)],
            Assert.Single(host.Publishes));
        Assert.Throws<InvalidOperationException>(ScriptOwnerCache.EndFixedFieldPublishDeferral);
    }

    [Fact]
    public void AdoptedBlobSparesTheLookupUntilTheGenerationMoves()
    {
        using var host = new FakeFixedBlobHost();
        (ScriptOwnerCache owner, _) = CreateBlobOwner(host);

        owner.AdoptFixedBlob(host.Blob);
        Assert.Equal(BlobInitialValue, ReadBlobField(owner));
        Assert.Equal(0, host.LookupCount);

        host.Generation++;
        Assert.Equal(BlobInitialValue, ReadBlobField(owner));
        Assert.Equal(1, host.LookupCount);

        host.Generation++;
        host.LookupStatus = StatusCode.ScriptNotFound;
        ScriptPacketException gone = Assert.Throws<ScriptPacketException>(
            () => ReadBlobField(owner));
        Assert.Equal(ScriptPacketStatus.NotFound, gone.Status);
        Assert.False(gone.Fatal);

        host.LookupStatus = StatusCode.InvalidHandle;
        ScriptPacketException replaced = Assert.Throws<ScriptPacketException>(
            () => ReadBlobField(owner));
        Assert.Equal(ScriptPacketStatus.IdentityMismatch, replaced.Status);
    }

    [Fact]
    public void BindAttachmentAdoptsFixedBlobBeforePhaseDispatch()
    {
        using var host = new FakeFixedBlobHost();
        using IDisposable shared = ScriptPacketTransport.PushSharedForTests(
            new ScriptPacketTransport(new ImplicitBatchExchange(), host));
        ScriptOwnerKey owner = ImplicitBatchExchange.Owner;
        FixedBlobReferenceScript.LayoutId = owner.LayoutId;
        ScriptRuntime.RegisterManagedScriptFactory<FixedBlobReferenceScript>(
            owner.TypeId,
            owner.LayoutId,
            typeof(FixedBlobReferenceScript).FullName!,
            0,
            static () => new FixedBlobReferenceScript());
        var script = new FixedBlobReferenceScript();
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            ScriptThread.MarkCurrent();
            ScriptBridge.InvokeBindAttachment(
                handle,
                owner.EntityBits,
                owner.TypeId,
                owner.TableOwnerId,
                enabled: 1,
                host.Blob);

            Assert.Equal(BlobInitialValue, script.ReadBlobField(FixedField));
            Assert.Equal(0, host.LookupCount);
        }
        finally
        {
            ScriptBridge.InvokeDestroy(handle, owner.EntityBits);
        }
    }

    [Fact]
    public void FixedPatchRevisionFetchesOnlyFixedMetadataOnce()
    {
        using var host = new FakeFixedBlobHost();
        (ScriptOwnerCache owner, ImplicitBatchExchange exchange) = CreateBlobOwner(host);

        Assert.Equal(31UL, owner.FixedPatchRevision());
        Assert.Equal(31UL, owner.FixedPatchRevision());

        Assert.Equal(["FETCH-METADATA:FIXED"], exchange.Operations);
    }

    [Fact]
    public void OnlyScriptOwnersOnABlobTransportUseTheBlob()
    {
        using var host = new FakeFixedBlobHost();
        var transport = new ScriptPacketTransport(new ImplicitBatchExchange(), host);
        var reference = new ScriptOwnerKey(
            ScriptOwnerKind.Reference,
            0xe01,
            0xe02,
            0xe03,
            0xe04,
            0xe05);

        Assert.False(ScriptOwnerCache.For(reference, transport).UsesFixedBlob);
        Assert.False(CreateOwner().Owner.UsesFixedBlob);
    }

    [Fact]
    public void ScriptReferenceReadRejectsAResolutionForAnotherRid()
    {
        using var host = new FakeFixedBlobHost();
        using IDisposable shared = ScriptPacketTransport.PushSharedForTests(
            new ScriptPacketTransport(new ImplicitBatchExchange(), host));
        ScriptOwnerKey owner = ImplicitBatchExchange.Owner;
        FixedBlobReferenceScript.LayoutId = owner.LayoutId;
        ScriptRuntime.RegisterManagedScriptFactory<FixedBlobReferenceScript>(
            owner.TypeId,
            owner.LayoutId,
            typeof(FixedBlobReferenceScript).FullName!,
            0,
            static () => new FixedBlobReferenceScript());
        var script = new FixedBlobReferenceScript();
        script.BindAttachment(new Entity { Bits = owner.EntityBits }, owner.TableOwnerId, enabled: true);
        ScriptThread.MarkCurrent();

        // The fake FETCH resolves the slot as null, so a blob that holds RID 0x10
        // disagrees with it and a blob that holds no RID agrees.
        InvalidDataException stale = Assert.Throws<InvalidDataException>(
            () => script.ReadReference(FixedReferenceField));
        Assert.Contains("holds RID 16", stale.Message);

        script.ClearReference(FixedReferenceField);
        Assert.Null(script.ReadReference(FixedReferenceField));
    }

    private static (ScriptOwnerCache Owner, ImplicitBatchExchange Exchange) CreateBlobOwner(
        FakeFixedBlobHost host)
    {
        var exchange = new ImplicitBatchExchange();
        var transport = new ScriptPacketTransport(exchange, host);
        return (ScriptOwnerCache.For(ImplicitBatchExchange.Owner, transport), exchange);
    }

    private static ulong ReadBlobField(ScriptOwnerCache owner)
        => owner.ReadFixed<ulong>(FixedField, 0, sizeof(ulong));

    private static byte[] EncodeBlobValue(ulong value)
    {
        var bytes = new byte[sizeof(ulong)];
        BinaryPrimitives.WriteUInt64LittleEndian(bytes, value);
        return bytes;
    }

    private static ulong[] PublishRecord(uint fieldId)
    {
        ScriptOwnerKey owner = ImplicitBatchExchange.Owner;
        return [owner.EntityBits, owner.TypeId, owner.LayoutId, owner.TableOwnerId, fieldId];
    }

    private sealed class FakeFixedBlobHost : IScriptFixedBlobHost, IDisposable
    {
        private const ushort SlotPage = 0;
        private const ushort SlotWordOffset = 1;
        private const int Length = sizeof(ulong);
        private readonly byte[] _bytes = new byte[Length];

        internal FakeFixedBlobHost()
        {
            BinaryPrimitives.WriteUInt64LittleEndian(_bytes, BlobInitialValue);
        }

        public uint Generation { get; set; } = 1;

        internal StatusCode LookupStatus { get; set; } = StatusCode.Ok;

        internal int LookupCount { get; private set; }

        internal List<ulong[]> Publishes { get; } = new();

        internal ulong Value => BinaryPrimitives.ReadUInt64LittleEndian(_bytes);

        internal ScriptFixedBlob Blob => new(SlotPage, SlotWordOffset, Length, Generation);

        public bool IsLive(ScriptFixedBlob blob)
            => blob.Generation != 0 &&
               blob.Page == SlotPage &&
               blob.WordOffset == SlotWordOffset &&
               blob.Length == Length &&
               blob.Generation == Generation;

        public StatusCode Lookup(ScriptOwnerKey owner, out ScriptFixedBlob blob)
        {
            LookupCount++;
            if (owner != ImplicitBatchExchange.Owner)
                throw new InvalidOperationException("Unexpected fixed-field blob lookup owner.");
            blob = LookupStatus == StatusCode.Ok ? Blob : default;
            return LookupStatus;
        }

        public bool TryRead(ScriptFixedBlob blob, int offset, Span<byte> destination)
        {
            if (!IsLive(blob) || offset < 0 || offset > Length || destination.Length > Length - offset)
                return false;
            _bytes.AsSpan(offset, destination.Length).CopyTo(destination);
            return true;
        }

        public bool TryWrite(ScriptFixedBlob blob, int offset, ReadOnlySpan<byte> source)
        {
            if (!IsLive(blob) || offset < 0 || offset > Length || source.Length > Length - offset)
                return false;
            source.CopyTo(_bytes.AsSpan(offset, source.Length));
            return true;
        }

        public void Publish(ReadOnlySpan<ulong> records) => Publishes.Add(records.ToArray());

        public void Dispose()
        {
        }
    }
}

internal sealed partial class FixedBlobReferenceScript : AcaciaScript
{
    internal static ulong LayoutId { get; set; }

    protected override ulong WovenScriptLayoutId => LayoutId;

    internal ulong ReadBlobField(uint fieldId)
        => ReadFixedField<ulong>(fieldId, 0, sizeof(ulong));

    internal object? ReadReference(uint fieldId)
        => ReadSerializedReferenceField<object>(fieldId, 0, "Target");

    internal void ClearReference(uint fieldId)
        => OwnerCache.WriteFixed(fieldId, 0, sizeof(ulong), 0UL);
}
