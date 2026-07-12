using System.Buffers.Binary;
using System.Runtime.InteropServices;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AggregateRootReferenceWriteBatchTests : IDisposable
{
    private const ulong EntityBits = 0x0000_0002_0000_0042;
    private const ulong ScriptTypeId = 0x7821_0034_4455_6677;
    private const ulong TableOwnerId = 73;
    private const ulong OtherTableOwnerId = 74;
    private const ulong TypeId = 0xA123_4567_89AB_CDEF;
    private const ulong LayoutId = 91;

    public AggregateRootReferenceWriteBatchTests()
    {
        ScriptReferenceRuntime.ResetForTests();
    }

    public void Dispose()
    {
        ScriptReferenceRuntime.ResetForTests();
    }

    [Fact]
    public void MixedFixedAndDynamicSiblingsUseOneUnionGraphTransaction()
    {
        using var native = new AggregateMutationNativeBridge();
        native.Fields["Root.Direct"] = U64(0);
        native.Fields["Root.Count"] = I32(7);
        native.Fields["Root.Array"] = I32(0);
        native.Fields["Root.List"] = I32(-1);
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        using var harness = AggregateRootReferenceBatchHarness.Create(EntityBits, ScriptTypeId);
        harness.SetFixed(0, U64(0));
        harness.SetFixed(8, I32(7));
        var first = new AggregateBatchReference(TypeId);
        var second = new AggregateBatchReference(TypeId + 1);
        first.Child = second;
        second.Child = first;

        harness.CommitMixed(first, second);

        ScriptReferenceCapturedMutation mutation = Assert.Single(native.Mutations);
        Assert.Equal(
            new[] { "Root.Array", "Root.Count", "Root.Direct", "Root.List" },
            mutation.Patches.Select(static patch => patch.FieldName));
        Assert.Equal(2, mutation.Nodes.Length);
        Assert.Same(first, mutation.Nodes[0].Reference);
        Assert.Same(second, mutation.Nodes[1].Reference);
        Assert.Equal(2UL, ReadU64(mutation.Nodes[0].FixedBlob.AsSpan()));
        Assert.Equal(1UL, ReadU64(mutation.Nodes[1].FixedBlob.AsSpan()));

        ScriptReferenceCapturedPatch array = mutation.Patches[0];
        Assert.Equal(3, ReadI32(array.DetachedReplacement.AsSpan()));
        Assert.Equal(1UL, ReadU64(array.DetachedReplacement.AsSpan().Slice(sizeof(int))));
        Assert.Equal(2UL, ReadU64(array.DetachedReplacement.AsSpan().Slice(sizeof(int) + sizeof(ulong))));
        Assert.Equal(1UL, ReadU64(array.DetachedReplacement.AsSpan().Slice(sizeof(int) + 2 * sizeof(ulong))));
        Assert.Equal(7, ReadI32(mutation.Patches[1].ExpectedPrevious.AsSpan()));
        Assert.Equal(42, ReadI32(mutation.Patches[1].DetachedReplacement.AsSpan()));
        Assert.Equal(1UL, ReadU64(mutation.Patches[2].DetachedReplacement.AsSpan()));
        Assert.Equal(2UL, ReadU64(mutation.Patches[3].DetachedReplacement.AsSpan().Slice(sizeof(int))));
        Assert.Equal(1, native.ApplyCalls);
        Assert.True(first.AcaciaReferenceAttachment.IsAttached);
        Assert.True(second.AcaciaReferenceAttachment.IsAttached);
        Assert.Equal(1, first.ClearCalls);
        Assert.Equal(1, second.ClearCalls);
    }

    [Fact]
    public void StaleSiblingRejectsWholeBatchWithoutPartialWrites()
    {
        using var native = new AggregateMutationNativeBridge
        {
            StaleFieldOnApply = "Root.Count",
            StaleReplacement = I32(8),
        };
        native.Fields["Root.Direct"] = U64(0);
        native.Fields["Root.Count"] = I32(7);
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        using var harness = AggregateRootReferenceBatchHarness.Create(EntityBits, ScriptTypeId);
        harness.SetFixed(0, U64(0));
        harness.SetFixed(8, I32(7));
        var reference = new AggregateBatchReference(TypeId);

        Assert.Throws<InvalidOperationException>(() => harness.CommitStale(reference));

        Assert.Equal(U64(0), native.Fields["Root.Direct"]);
        Assert.Equal(I32(8), native.Fields["Root.Count"]);
        Assert.Equal(1, native.ApplyCalls);
        Assert.True(reference.AcaciaReferenceAttachment.IsDetached);
        Assert.Equal(0, reference.ClearCalls);
    }

    [Fact]
    public void MultipleAttachedOwnersAreRejectedBeforeNativeMutation()
    {
        using var native = new AggregateMutationNativeBridge { ExistingTableOwnerId = TableOwnerId };
        native.Fields["Root.Alpha"] = I32(0);
        native.Fields["Root.Beta"] = I32(0);
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        using var harness = AggregateRootReferenceBatchHarness.Create(EntityBits, ScriptTypeId);
        var first = Attached(3, TableOwnerId, TypeId);
        var second = Attached(4, OtherTableOwnerId, TypeId + 1);

        Assert.Throws<InvalidOperationException>(() => harness.CommitCrossOwner(first, second));

        Assert.Equal(0, native.ApplyCalls);
    }

    [Fact]
    public void ReferenceSetCanonicalizesNullAndExactAttachedIdentities()
    {
        using var native = new AggregateMutationNativeBridge { ExistingTableOwnerId = TableOwnerId };
        native.Fields["Root.Set"] = I32(0);
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        using var harness = AggregateRootReferenceBatchHarness.Create(EntityBits, ScriptTypeId);
        AggregateBatchReference high = Attached(9, TableOwnerId, TypeId);
        AggregateBatchReference low = Attached(3, TableOwnerId, TypeId + 1);
        AggregateBatchReference duplicateLow = Attached(3, TableOwnerId, TypeId + 1);
        var values = new HashSet<AggregateBatchReference> { high, low, duplicateLow, null! };

        harness.CommitSet(values);

        ScriptReferenceCapturedPatch patch = Assert.Single(Assert.Single(native.Mutations).Patches);
        ReadOnlySpan<byte> replacement = patch.DetachedReplacement.AsSpan();
        Assert.Equal(3, ReadI32(replacement));
        Assert.Equal(0UL, ReadU64(replacement.Slice(sizeof(int))));
        Assert.Equal(
            ScriptReferenceGraphCapture.AttachedReferenceMarker | 3,
            ReadU64(replacement.Slice(sizeof(int) + sizeof(ulong))));
        Assert.Equal(
            ScriptReferenceGraphCapture.AttachedReferenceMarker | 9,
            ReadU64(replacement.Slice(sizeof(int) + 2 * sizeof(ulong))));
        Assert.Empty(Assert.Single(native.Mutations).Nodes);
    }

    [Fact]
    public void NullReferenceCollectionUsesNoTableMutationWithoutCollection()
    {
        using var native = new AggregateMutationNativeBridge();
        native.Fields["Root.Array"] = I32(0);
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        using var harness = AggregateRootReferenceBatchHarness.Create(EntityBits, ScriptTypeId);

        harness.CommitNullArray();

        ScriptReferenceCapturedMutation mutation = Assert.Single(native.Mutations);
        ScriptReferenceCapturedPatch patch = Assert.Single(mutation.Patches);
        Assert.Equal(I32(-1), patch.DetachedReplacement.ToArray());
        Assert.Empty(mutation.Nodes);
        Assert.Equal(2U, native.LastToken.Flags);
        Assert.Equal(0, native.CollectCalls);
    }

    [Fact]
    public void AggregateDictionaryKeysSortBeforeDirectRidValuesShareGraph()
    {
        using var native = new AggregateMutationNativeBridge();
        native.Fields["Root.Map"] = I32(0);
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        using var harness = AggregateRootReferenceBatchHarness.Create(EntityBits, ScriptTypeId);
        var first = new AggregateBatchReference(TypeId);
        var second = new AggregateBatchReference(TypeId + 1);
        var values = new Dictionary<AggregateBatchKey, AggregateBatchReference>
        {
            [new AggregateBatchKey(2)] = second,
            [new AggregateBatchKey(1)] = first,
        };

        harness.CommitAggregateDictionary(values);

        ScriptReferenceCapturedMutation mutation = Assert.Single(native.Mutations);
        ScriptReferenceCapturedPatch patch = Assert.Single(mutation.Patches);
        ReadOnlySpan<byte> replacement = patch.DetachedReplacement.AsSpan();
        Assert.Equal(2, ReadI32(replacement));
        Assert.Equal(4, ReadI32(replacement.Slice(4)));
        Assert.Equal(1, ReadI32(replacement.Slice(8)));
        Assert.Equal(1UL, ReadU64(replacement.Slice(12)));
        Assert.Equal(4, ReadI32(replacement.Slice(20)));
        Assert.Equal(2, ReadI32(replacement.Slice(24)));
        Assert.Equal(2UL, ReadU64(replacement.Slice(28)));
        Assert.Same(first, mutation.Nodes[0].Reference);
        Assert.Same(second, mutation.Nodes[1].Reference);
    }

    [Fact]
    public void RidStagingValidatesNameOffsetTypeAndKeyCodecContract()
    {
        using var harness = AggregateRootReferenceBatchHarness.Create(EntityBits, ScriptTypeId);

        Assert.Throws<ArgumentException>(harness.StageWhitespaceName);
        Assert.Throws<OverflowException>(harness.StageNegativeOffset);
        Assert.Throws<InvalidOperationException>(harness.StageNonWovenReference);
        Assert.Throws<InvalidOperationException>(harness.StageAggregateKeyWithoutCodecs);
        Assert.Throws<InvalidOperationException>(harness.StageScalarKeyWithCodecs);
        Assert.Throws<ArgumentOutOfRangeException>(harness.StageRidDictionaryKey);
    }

    private static AggregateBatchReference Attached(
        ulong referenceId,
        ulong tableOwnerId,
        ulong typeId)
    {
        var reference = new AggregateBatchReference(typeId);
        reference.BindAcaciaReference(
            EntityBits,
            tableOwnerId,
            referenceId,
            typeId,
            LayoutId);
        return reference;
    }

    private static byte[] I32(int value)
    {
        var bytes = new byte[sizeof(int)];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, value);
        return bytes;
    }

    private static byte[] U64(ulong value)
    {
        var bytes = new byte[sizeof(ulong)];
        BinaryPrimitives.WriteUInt64LittleEndian(bytes, value);
        return bytes;
    }

    private static int ReadI32(ReadOnlySpan<byte> bytes) =>
        BinaryPrimitives.ReadInt32LittleEndian(bytes);

    private static ulong ReadU64(ReadOnlySpan<byte> bytes) =>
        BinaryPrimitives.ReadUInt64LittleEndian(bytes);
}

internal sealed class AggregateRootReferenceBatchHarness : AcaciaScript, IDisposable
{
    private readonly byte[] _blob = new byte[64];
    private readonly ManagedGCHandle _blobHandle;

    internal AggregateRootReferenceBatchHarness()
    {
        _blobHandle = ManagedGCHandle.Alloc(_blob, GCHandleType.Pinned);
        PinScriptFieldBlobForTests(_blobHandle.AddrOfPinnedObject(), _blob.Length);
    }

    internal static AggregateRootReferenceBatchHarness Create(
        ulong entityBits,
        ulong scriptTypeId)
    {
        ScriptRuntime.RegisterManagedScriptFactory<AggregateRootReferenceBatchHarness>(
            scriptTypeId,
            typeof(AggregateRootReferenceBatchHarness).FullName!,
            callbackMask: 0,
            static () => new AggregateRootReferenceBatchHarness());
        return new AggregateRootReferenceBatchHarness
        {
            Entity = new EntityRef(new Entity { Bits = entityBits }),
        };
    }

    internal void SetFixed(int offset, ReadOnlySpan<byte> value) => value.CopyTo(_blob.AsSpan(offset));

    internal void CommitMixed(AggregateBatchReference first, AggregateBatchReference second) =>
        RunOnScriptThread(() =>
        {
            AggregateRootWriteBatch batch = BeginAggregateRootWrite();
            batch.StageSerializedReference("Root.Direct", 0, first);
            batch.StageValue("Root.Count", 8, 1, 42);
            batch.StageArraySerializedReferences("Root.Array", new[] { first, second, first });
            batch.StageListSerializedReferences("Root.List", new List<AggregateBatchReference> { second });
            CommitAggregateRootWrite(batch);
        });

    internal void CommitStale(AggregateBatchReference reference) => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageSerializedReference("Root.Direct", 0, reference);
        batch.StageValue("Root.Count", 8, 1, 42);
        CommitAggregateRootWrite(batch);
    });

    internal void CommitCrossOwner(AggregateBatchReference first, AggregateBatchReference second) =>
        RunOnScriptThread(() =>
        {
            AggregateRootWriteBatch batch = BeginAggregateRootWrite();
            batch.StageArraySerializedReferences("Root.Alpha", new[] { first });
            batch.StageListSerializedReferences("Root.Beta", new List<AggregateBatchReference> { second });
            CommitAggregateRootWrite(batch);
        });

    internal void CommitSet(HashSet<AggregateBatchReference> values) => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageHashSetSerializedReferences("Root.Set", values);
        CommitAggregateRootWrite(batch);
    });

    internal void CommitNullArray() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageArraySerializedReferences<AggregateBatchReference>("Root.Array", null);
        CommitAggregateRootWrite(batch);
    });

    internal void CommitAggregateDictionary(
        Dictionary<AggregateBatchKey, AggregateBatchReference> values) => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageDictionarySerializedReferences(
            "Root.Map",
            19,
            values,
            EncodeKey,
            DecodeKey);
        CommitAggregateRootWrite(batch);
    });

    internal void StageWhitespaceName() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageSerializedReference<AggregateBatchReference>(" ", 0, null);
    });

    internal void StageNegativeOffset() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageSerializedReference<AggregateBatchReference>("Root.Direct", -1, null);
    });

    internal void StageNonWovenReference() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageSerializedReference("Root.Direct", 0, new object());
    });

    internal void StageAggregateKeyWithoutCodecs() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageDictionarySerializedReferences<AggregateBatchKey, AggregateBatchReference>(
            "Root.Map",
            19,
            null,
            null,
            null);
    });

    internal void StageScalarKeyWithCodecs() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageDictionarySerializedReferences(
            "Root.Map",
            1,
            new Dictionary<int, AggregateBatchReference>(),
            static key => AggregateRootReferenceBatchHarness.EncodeIntKey(key),
            static bytes => BinaryPrimitives.ReadInt32LittleEndian(bytes));
    });

    internal void StageRidDictionaryKey() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageDictionarySerializedReferences<int, AggregateBatchReference>(
            "Root.Map",
            ScriptReferenceWireEncoding.FixedTagReferenceRid,
            null,
            null,
            null);
    });

    public void Dispose()
    {
        if (_blobHandle.IsAllocated)
            _blobHandle.Free();
    }

    private static byte[] EncodeKey(AggregateBatchKey key)
    {
        var bytes = new byte[2 * sizeof(int)];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, sizeof(int));
        BinaryPrimitives.WriteInt32LittleEndian(bytes.AsSpan(sizeof(int)), key.Value);
        return bytes;
    }

    private static AggregateBatchKey DecodeKey(byte[] bytes) =>
        new(BinaryPrimitives.ReadInt32LittleEndian(bytes.AsSpan(sizeof(int))));

    private static byte[] EncodeIntKey(int key)
    {
        var bytes = new byte[sizeof(int)];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, key);
        return bytes;
    }

    private static void RunOnScriptThread(Action action)
    {
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                ScriptThread.MarkCurrent();
                action();
            }
            catch (Exception error)
            {
                failure = error;
            }
        });
        thread.Start();
        thread.Join();
        if (failure is not null)
            System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(failure).Throw();
    }
}

internal readonly record struct AggregateBatchKey(int Value);

internal sealed class AggregateBatchReference : IAcaciaReferenceObject
{
    private readonly ulong _typeId;
    private ReferenceAttachment _attachment;

    internal AggregateBatchReference(ulong typeId)
    {
        _typeId = typeId;
    }

    internal AggregateBatchReference? Child { get; set; }

    internal int ClearCalls { get; private set; }

    public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

    public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
    {
        writer.BeginPayload(_typeId, sizeof(ulong), []);
        writer.WriteFixedReference(0, Child);
    }

    public void ClearAcaciaReferenceScratch()
    {
        ClearCalls++;
        Child = null;
    }

    public void BindAcaciaReference(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId)
    {
        _attachment = _attachment.Bind(entityBits, tableOwnerId, referenceId, typeId, layoutId);
    }

    public void InvalidateAcaciaReference(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId)
    {
        _attachment = _attachment.Invalidate(
            entityBits,
            tableOwnerId,
            referenceId,
            typeId,
            layoutId);
    }
}

internal sealed class AggregateMutationNativeBridge : IScriptReferenceNativeBridge, IDisposable
{
    private const ulong NewTableOwnerId = 73;
    private const ulong FirstReferenceId = 100;
    private const ulong LayoutId = 91;

    private readonly Dictionary<ulong, ulong> _installedHandles = new();
    private ScriptReferenceMutationResult? _lastResult;

    internal Dictionary<string, byte[]> Fields { get; } = new(StringComparer.Ordinal);

    internal List<ScriptReferenceCapturedMutation> Mutations { get; } = new();

    internal ulong ExistingTableOwnerId { get; set; }

    internal string? StaleFieldOnApply { get; set; }

    internal byte[]? StaleReplacement { get; set; }

    internal int ApplyCalls { get; private set; }

    internal int CollectCalls { get; private set; }

    internal ScriptReferenceMutationToken LastToken { get; private set; }

    public string? TakeLastErrorDetail() => null;

    public StatusCode Resolve(
        ScriptReferenceResolveRequest request,
        out ScriptReferenceResolvedView view)
    {
        view = default;
        return StatusCode.InternalError;
    }

    public StatusCode TryInstallGcHandle(
        ulong entityBits,
        ScriptReferenceResolvedView view,
        ulong candidateGcHandle,
        out ulong winnerGcHandle)
    {
        _installedHandles.Add(view.ReferenceId, candidateGcHandle);
        winnerGcHandle = candidateGcHandle;
        return StatusCode.Ok;
    }

    public StatusCode GetScriptMutationField(
        ulong entityBits,
        ulong scriptTypeId,
        string fieldName,
        byte[]? destination,
        out int requiredLength)
    {
        if (!Fields.TryGetValue(fieldName, out byte[]? bytes))
        {
            requiredLength = 0;
            return StatusCode.InvalidArgument;
        }
        requiredLength = bytes.Length;
        if (destination is not null)
        {
            if (destination.Length < bytes.Length)
                return StatusCode.InvalidArgument;
            bytes.CopyTo(destination, 0);
        }
        return StatusCode.Ok;
    }

    public StatusCode GetTableRevision(
        ulong entityBits,
        ulong tableOwnerId,
        out ulong revision)
    {
        revision = 1;
        return StatusCode.Ok;
    }

    public StatusCode GetFixedBlob(
        ReferenceAttachment attachment,
        out ScriptReferenceFixedBlobView view)
    {
        view = default;
        return StatusCode.InternalError;
    }

    public StatusCode GetDynamicField(
        ReferenceAttachment attachment,
        string fieldName,
        byte[]? destination,
        out int requiredLength)
    {
        requiredLength = 0;
        return StatusCode.InternalError;
    }

    public StatusCode SetDynamicField(
        ReferenceAttachment attachment,
        string fieldName,
        ReadOnlySpan<byte> value) => StatusCode.InternalError;

    public StatusCode ApplyMutation(
        ScriptReferenceMutationSource source,
        ScriptReferenceCapturedMutation mutation,
        out ScriptReferenceMutationResult? result)
    {
        ApplyCalls++;
        Mutations.Add(mutation);
        if (StaleFieldOnApply is not null)
        {
            Fields[StaleFieldOnApply] = StaleReplacement?.ToArray() ?? [];
            StaleFieldOnApply = null;
        }
        foreach (ScriptReferenceCapturedPatch patch in mutation.Patches)
        {
            if (!Fields.TryGetValue(patch.FieldName, out byte[]? current) ||
                !current.AsSpan().SequenceEqual(patch.ExpectedPrevious.AsSpan()))
            {
                result = null;
                return StatusCode.InvalidArgument;
            }
        }

        ulong tableOwnerId = mutation.ExternalTableOwnerId != 0
            ? mutation.ExternalTableOwnerId
            : ExistingTableOwnerId != 0
                ? ExistingTableOwnerId
                : NewTableOwnerId;
        bool noTable = ExistingTableOwnerId == 0 &&
            mutation.ExternalTableOwnerId == 0 &&
            mutation.Nodes.Length == 0;
        uint flags = noTable
            ? 2U
            : ExistingTableOwnerId == 0 && mutation.ExternalTableOwnerId == 0
                ? 1U
                : 0U;
        ulong firstReferenceId = mutation.Nodes.Length == 0 ? 0 : FirstReferenceId;
        var adopted = new ScriptReferenceAdoptedIdentity[mutation.Nodes.Length];
        for (int index = 0; index < adopted.Length; index++)
        {
            adopted[index] = new ScriptReferenceAdoptedIdentity(
                tableOwnerId,
                checked(firstReferenceId + (ulong)index),
                mutation.Nodes[index].ConcreteTypeId,
                checked(LayoutId + (ulong)index));
        }
        LastToken = new ScriptReferenceMutationToken(
            tableOwnerId,
            PostRevision: 2,
            SourceOwnerTypeId: source.OwnerTypeId,
            SourceReferenceId: source.ReferenceId,
            PrePayloadFingerprintLow: 11,
            PrePayloadFingerprintHigh: 12,
            PostPayloadFingerprintLow: 13,
            PostPayloadFingerprintHigh: 14,
            FirstReferenceId: firstReferenceId,
            NodeCount: checked((uint)mutation.Nodes.Length),
            SourceOwnerKind: source.OwnerKind,
            Flags: flags);
        _lastResult = new ScriptReferenceMutationResult(LastToken, adopted);
        result = _lastResult;
        foreach (ScriptReferenceCapturedPatch patch in mutation.Patches)
            Fields[patch.FieldName] = patch.DetachedReplacement.ToArray();
        if (!noTable)
            ExistingTableOwnerId = tableOwnerId;
        return StatusCode.Ok;
    }

    public StatusCode RollbackMutation(
        ScriptReferenceMutationSource source,
        ScriptReferenceCapturedMutation mutation,
        ScriptReferenceMutationToken token,
        out ScriptReferenceCollectedIdentity[] collected)
    {
        ScriptReferenceAdoptedIdentity[] adopted = _lastResult?.Adopted ?? [];
        collected = new ScriptReferenceCollectedIdentity[adopted.Length];
        for (int index = 0; index < adopted.Length; index++)
        {
            ScriptReferenceAdoptedIdentity identity = adopted[index];
            _installedHandles.Remove(identity.ReferenceId, out ulong handle);
            collected[index] = new ScriptReferenceCollectedIdentity(
                identity.TableOwnerId,
                identity.ReferenceId,
                identity.ConcreteTypeId,
                identity.LayoutId,
                handle);
        }
        return StatusCode.Ok;
    }

    public StatusCode Collect(
        ulong entityBits,
        ulong tableOwnerId,
        out ScriptReferenceCollectedIdentity[] collected)
    {
        CollectCalls++;
        collected = [];
        return StatusCode.Ok;
    }

    public void Dispose()
    {
        foreach (ulong handleValue in _installedHandles.Values)
        {
            ManagedGCHandle handle = ManagedGCHandle.FromIntPtr(
                IntPtr.Size == 8
                    ? new IntPtr(unchecked((long)handleValue))
                    : new IntPtr(unchecked((int)(uint)handleValue)));
            if (handle.IsAllocated)
                handle.Free();
        }
        _installedHandles.Clear();
    }
}
