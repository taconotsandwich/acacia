using System.Buffers.Binary;
using Xunit;
using ManagedGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tests;

public sealed class ScriptReferenceCollectionStorageBackendTests : IDisposable
{
    private const ulong EntityBits = 0x1234;
    private const ulong TableOwnerId = 0x5678;
    private const ulong OwnerReferenceId = 7;
    private const ulong TargetReferenceId = 23;
    private const ulong OwnerTypeId = 0x1001;
    private const ulong TargetTypeId = 0x1002;
    private const ulong LayoutId = 0x2001;
    private const ulong ArrayScriptTypeId = 0xA771;

    public ScriptReferenceCollectionStorageBackendTests()
    {
        ScriptThread.MarkCurrent();
        ScriptReferenceRuntime.ResetForTests();
    }

    public void Dispose()
    {
        ScriptReferenceRuntime.ResetForTests();
    }

    [Fact]
    public void ProductionFactoriesCacheOneAdapterPerOwner()
    {
        var reference = new TestReference();
        Assert.Same(
            ScriptReferenceCollectionStorageBackend.For(reference),
            ScriptReferenceCollectionStorageBackend.For(reference));

        var script = new FakeCollectionScript();
        Assert.Same(
            ScriptReferenceCollectionStorageBackend.For(script),
            ScriptReferenceCollectionStorageBackend.For(script));
    }

    [Fact]
    public void ReadsValidateNullCountsBoundsAndTrailingBytes()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        using var native = new CollectionNativeBridge
        {
            DynamicBytes = IntSequence(4, 9),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        ScriptReferenceCollectionStorageBackend backend = Backend(owner, native);
        var list = new AcaciaScriptList<int>(backend, "Values", ScriptCollectionCodec<int>.CreateValue(1));

        Assert.Equal(2, list.Count);
        Assert.Equal(4, list[0]);
        Assert.Equal(9, list[1]);
        Assert.Throws<ArgumentOutOfRangeException>(() => _ = list[2]);

        native.DynamicBytes = ScriptReferenceWireEncoding.NullCollection.ToArray();
        Assert.Throws<NullReferenceException>(() => _ = list.Count);

        native.DynamicBytes = [1, 0, 0, 0, 1, 2];
        Assert.Throws<InvalidOperationException>(() => _ = list.Count);

        native.DynamicBytes = [0, 0, 0, 0, 99];
        Assert.Throws<InvalidOperationException>(() => _ = list.Count);
    }

    [Fact]
    public void EveryMutationReplacesOneExactSnapshotAndInvalidatesEnumerators()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        using var native = new CollectionNativeBridge
        {
            DynamicBytes = IntSequence(1, 2),
            TableRevision = 10,
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        ScriptReferenceCollectionStorageBackend backend = Backend(owner, native);
        var list = new AcaciaScriptList<int>(backend, "Values", ScriptCollectionCodec<int>.CreateValue(1));

        AcaciaScriptList<int>.Enumerator enumerator = list.GetEnumerator();
        list[0] = 7;
        Assert.Equal(new[] { 7, 2 }, list.ToArray());
        Assert.Throws<InvalidOperationException>(() => enumerator.MoveNext());
        list.Add(3);
        Assert.True(list.Remove(2));
        Assert.Equal(new[] { 7, 3 }, list.ToArray());

        native.DynamicBytes = IntDictionary((2, 20), (1, 10));
        var dictionary = new AcaciaScriptDictionary<int, int>(
            backend,
            "Map",
            ScriptCollectionCodec<int>.CreateValue(1),
            ScriptCollectionCodec<int>.CreateValue(1));
        Assert.Equal(10, dictionary[1]);
        dictionary[1] = 11;
        Assert.True(dictionary.TryAdd(3, 30));
        Assert.True(dictionary.Remove(2));
        Assert.Equal(11, dictionary[1]);
        Assert.Equal(30, dictionary[3]);

        native.DynamicBytes = IntSequence(3, 1);
        var set = new AcaciaScriptHashSet<int>(
            backend,
            "Set",
            ScriptCollectionCodec<int>.CreateValue(1));
        Assert.False(set.Add(1));
        Assert.True(set.Add(2));
        Assert.True(set.Remove(3));
        Assert.True(set.SetEquals(new[] { 1, 2 }));

        Assert.Equal(8, native.MutationCount);
    }

    [Fact]
    public void HashRolesUseManagedFloatEqualityRatherThanRawBitEquality()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        using var native = new CollectionNativeBridge
        {
            DynamicBytes = FloatSequence(BitConverter.Int32BitsToSingle(unchecked((int)0x80000000))),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        ScriptReferenceCollectionStorageBackend backend = Backend(owner, native);
        var set = new AcaciaScriptHashSet<float>(
            backend,
            "Set",
            ScriptCollectionCodec<float>.CreateValue(0));

        Assert.False(set.Add(0f));
        Assert.True(set.Comparer.Equals(-0f, 0f));

        native.DynamicBytes = FloatDictionary(
            BitConverter.Int32BitsToSingle(unchecked((int)0x80000000)),
            42);
        var dictionary = new AcaciaScriptDictionary<float, int>(
            backend,
            "Map",
            ScriptCollectionCodec<float>.CreateValue(0),
            ScriptCollectionCodec<int>.CreateValue(1));
        Assert.True(dictionary.TryGetValue(0f, out int value));
        Assert.Equal(42, value);

        native.DynamicBytes = FloatSequence(BitConverter.Int32BitsToSingle(unchecked((int)0x7FC01234)));
        Assert.False(set.Add(float.NaN));
    }

    [Fact]
    public void DirectRidReadsUseRoleAwareResolutionAndMutationUsesOneUnionGraph()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        var target = Attached(TargetReferenceId, TargetTypeId);
        using var native = new CollectionNativeBridge(target)
        {
            DynamicBytes = RidSequence(TargetReferenceId),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        ScriptReferenceCollectionStorageBackend backend = Backend(owner, native);
        ScriptCollectionCodec<TestReference> codec = ScriptCollectionCodec<TestReference>.CreateReferenceRid();
        var list = new AcaciaScriptList<TestReference>(backend, "Refs", codec);

        Assert.Same(target, list[0]);
        Assert.Equal(ReferenceFieldRole.DynamicElement, native.LastResolveRequest.Role);
        Assert.Equal("Refs", native.LastResolveRequest.FieldName);
        Assert.Null(native.LastResolveRequest.AggregatePath);

        native.DynamicBytes = RidDictionary(1, TargetReferenceId);
        var dictionary = new AcaciaScriptDictionary<int, TestReference>(
            backend,
            "Map",
            ScriptCollectionCodec<int>.CreateValue(1),
            codec);
        Assert.Same(target, dictionary[1]);
        Assert.Equal(ReferenceFieldRole.DynamicValue, native.LastResolveRequest.Role);

        native.DynamicBytes = RidSequence(TargetReferenceId);
        var set = new AcaciaScriptHashSet<TestReference>(backend, "Set", codec);
        Assert.False(set.Add(target));
        Assert.False(set.Remove(new TestReference()));
        var sameIdentity = Attached(TargetReferenceId, TargetTypeId);
        Assert.True(set.Comparer.Equals(target, sameIdentity));
        Assert.Equal(set.Comparer.GetHashCode(target), set.Comparer.GetHashCode(sameIdentity));

        var collected = Attached(99, TargetTypeId);
        collected.InvalidateAcaciaReference(EntityBits, TableOwnerId, 99, TargetTypeId, LayoutId);
        Assert.Throws<InvalidOperationException>(() => set.Contains(collected));

        native.DynamicBytes = RidSequence(TargetReferenceId);
        var detached = new TestReference();
        list.Add(detached);
        ScriptReferenceCapturedMutation mutation = Assert.Single(native.Mutations);
        ScriptReferenceCapturedPatch patch = Assert.Single(mutation.Patches);
        byte[] replacement = patch.DetachedReplacement.ToArray();
        Assert.Equal(2, BinaryPrimitives.ReadInt32LittleEndian(replacement));
        Assert.Equal(
            ScriptReferenceGraphCapture.AttachedReferenceMarker | TargetReferenceId,
            BinaryPrimitives.ReadUInt64LittleEndian(replacement.AsSpan(sizeof(int))));
        Assert.Equal(
            1UL,
            BinaryPrimitives.ReadUInt64LittleEndian(replacement.AsSpan(sizeof(int) + sizeof(ulong))));
        ScriptReferenceCapturedMutationNode node = Assert.Single(mutation.Nodes);
        Assert.Same(detached, node.Reference);
    }

    [Fact]
    public void RidAggregateReadsResolveLeafPathsAndMutationsPreserveOneUnionGraph()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        var target = Attached(TargetReferenceId, TargetTypeId);
        using var native = new CollectionNativeBridge(target)
        {
            DynamicBytes = RidAggregateSequence((7, TargetReferenceId)),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        ScriptReferenceCollectionStorageBackend backend = Backend(owner, native);
        ScriptCollectionCodec<RidAggregateValue> codec =
            ScriptCollectionCodec<RidAggregateValue>.CreateReferenceAggregate(
                EncodeRidAggregate,
                DecodeRidAggregate);
        var list = new AcaciaScriptList<RidAggregateValue>(backend, "Values", codec);

        RidAggregateValue first = list[0];
        Assert.Equal(7, first.Number);
        Assert.Same(target, first.Reference);
        Assert.Equal("Reference", native.LastResolveRequest.AggregatePath);
        Assert.Equal(ReferenceFieldRole.DynamicElement, native.LastResolveRequest.Role);

        var detached = new TestReference();
        list.Add(new RidAggregateValue(8, detached));
        ScriptReferenceCapturedMutation mutation = Assert.Single(native.Mutations);
        ScriptReferenceCapturedPatch patch = Assert.Single(mutation.Patches);
        byte[] replacement = patch.DetachedReplacement.ToArray();
        Assert.Equal(2, BinaryPrimitives.ReadInt32LittleEndian(replacement));
        Assert.Equal(7, BinaryPrimitives.ReadInt32LittleEndian(replacement.AsSpan(8)));
        Assert.Equal(
            ScriptReferenceGraphCapture.AttachedReferenceMarker | TargetReferenceId,
            BinaryPrimitives.ReadUInt64LittleEndian(replacement.AsSpan(12)));
        Assert.Equal(8, BinaryPrimitives.ReadInt32LittleEndian(replacement.AsSpan(24)));
        Assert.Equal(1UL, BinaryPrimitives.ReadUInt64LittleEndian(replacement.AsSpan(28)));
        Assert.Same(detached, Assert.Single(mutation.Nodes).Reference);

        IEqualityComparer<RidAggregateValue> comparer = codec.Comparer;
        Assert.True(comparer.Equals(
            new RidAggregateValue(9, detached),
            new RidAggregateValue(9, detached)));
        Assert.False(comparer.Equals(
            new RidAggregateValue(9, detached),
            new RidAggregateValue(9, new TestReference())));
        Assert.Equal(
            comparer.GetHashCode(new RidAggregateValue(9, detached)),
            comparer.GetHashCode(new RidAggregateValue(9, detached)));

        native.Mutations.Clear();
        native.DynamicBytes = RidAggregateSequence((9, TargetReferenceId));
        var set = new AcaciaScriptHashSet<RidAggregateValue>(backend, "Set", codec);
        Assert.False(set.Add(new RidAggregateValue(9, target)));
        Assert.True(set.Add(new RidAggregateValue(10, detached)));
        byte[] setReplacement = Assert.Single(native.Mutations).Patches.Single()
            .DetachedReplacement.ToArray();
        Assert.Equal(2, BinaryPrimitives.ReadInt32LittleEndian(setReplacement));
        Assert.True(setReplacement.AsSpan(4, 16).SequenceCompareTo(
            setReplacement.AsSpan(20, 16)) < 0);

        detached.BindAcaciaReference(EntityBits, TableOwnerId, 99, TargetTypeId, LayoutId);
        detached.InvalidateAcaciaReference(EntityBits, TableOwnerId, 99, TargetTypeId, LayoutId);
        Assert.Throws<InvalidOperationException>(() =>
            comparer.GetHashCode(new RidAggregateValue(10, detached)));

        ScriptReferenceCollectionStorageBackend staleBackend =
            ScriptReferenceCollectionStorageBackend.ForTests(
                owner,
                _ => throw new InvalidOperationException(
                    "stale RID aggregate snapshot"));
        native.DynamicBytes = RidAggregateSequence((7, TargetReferenceId));
        var staleList = new AcaciaScriptList<RidAggregateValue>(
            staleBackend,
            "Stale",
            codec);
        InvalidOperationException stale = Assert.Throws<InvalidOperationException>(() =>
            staleList.Add(new RidAggregateValue(11, new TestReference())));
        Assert.Contains("stale", stale.Message, StringComparison.Ordinal);

        Exception? offThread = null;
        var thread = new Thread(() =>
        {
            try
            {
                _ = set.Count;
            }
            catch (Exception error)
            {
                offThread = error;
            }
        });
        thread.Start();
        thread.Join();
        Assert.IsType<InvalidOperationException>(offThread);
    }

    [Fact]
    public void ReferenceArraysPreserveNullEmptyLengthAndIndexSemantics()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        using var native = new CollectionNativeBridge
        {
            DynamicBytes = ScriptReferenceWireEncoding.NullCollection.ToArray(),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        ScriptReferenceCollectionStorageBackend backend = Backend(owner, native);

        Assert.Throws<NullReferenceException>(() => backend.ReadReferenceArrayLength<TestReference>("Refs"));
        Assert.Throws<NullReferenceException>(() => backend.ReadReferenceArrayElement<TestReference>("Refs", 0));
        Assert.Throws<NullReferenceException>(() =>
            backend.WriteReferenceArrayElement<TestReference>("Refs", 0, null));

        native.DynamicBytes = RidSequence();
        Assert.Equal(0, backend.ReadReferenceArrayLength<TestReference>("Refs"));
        Assert.Throws<IndexOutOfRangeException>(() =>
            backend.ReadReferenceArrayElement<TestReference>("Refs", 0));
        Assert.Throws<IndexOutOfRangeException>(() =>
            backend.WriteReferenceArrayElement<TestReference>("Refs", -1, null));
    }

    [Fact]
    public void ReferenceArrayElementWriteKeepsLengthAndUsesOneExactPatch()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        var target = Attached(TargetReferenceId, TargetTypeId);
        using var native = new CollectionNativeBridge(target)
        {
            DynamicBytes = RidSequence(TargetReferenceId, 0),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        ScriptReferenceCapturedMutation? captured = null;
        ScriptReferenceCollectionStorageBackend backend =
            ScriptReferenceCollectionStorageBackend.ForTests(
                owner,
                mutation =>
                {
                    captured = mutation;
                    return TableOwnerId;
                });

        Assert.Same(target, backend.ReadReferenceArrayElement<TestReference>("Refs", 0));
        Assert.Null(backend.ReadReferenceArrayElement<TestReference>("Refs", 1));
        backend.WriteReferenceArrayElement("Refs", 1, target);

        ScriptReferenceCapturedPatch patch = Assert.Single(captured!.Patches);
        Assert.Equal(RidSequence(TargetReferenceId, 0), patch.ExpectedPrevious.ToArray());
        byte[] replacement = patch.DetachedReplacement.ToArray();
        Assert.Equal(sizeof(int) + 2 * sizeof(ulong), replacement.Length);
        Assert.Equal(2, BinaryPrimitives.ReadInt32LittleEndian(replacement));
        Assert.Equal(
            ScriptReferenceGraphCapture.AttachedReferenceMarker | TargetReferenceId,
            BinaryPrimitives.ReadUInt64LittleEndian(replacement.AsSpan(sizeof(int))));
        Assert.Equal(
            ScriptReferenceGraphCapture.AttachedReferenceMarker | TargetReferenceId,
            BinaryPrimitives.ReadUInt64LittleEndian(replacement.AsSpan(sizeof(int) + sizeof(ulong))));
        Assert.Empty(captured.Nodes);
    }

    [Fact]
    public void WholeReferenceArrayUsesOneUnionGraphAndRejectsCrossOwnerEdges()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        using var native = new CollectionNativeBridge
        {
            DynamicBytes = ScriptReferenceWireEncoding.NullCollection.ToArray(),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        ScriptReferenceCapturedMutation? captured = null;
        int submitCalls = 0;
        ScriptReferenceCollectionStorageBackend backend =
            ScriptReferenceCollectionStorageBackend.ForTests(
                owner,
                mutation =>
                {
                    submitCalls++;
                    captured = mutation;
                    return TableOwnerId;
                });

        var shared = new TestReference();
        backend.ReplaceWholeReferenceArray(
            "Refs",
            new TestReference[] { shared, shared, null! });

        Assert.Equal(1, submitCalls);
        Assert.Single(captured!.Nodes);
        byte[] replacement = Assert.Single(captured.Patches).DetachedReplacement.ToArray();
        Assert.Equal(3, BinaryPrimitives.ReadInt32LittleEndian(replacement));
        Assert.Equal(1UL, BinaryPrimitives.ReadUInt64LittleEndian(replacement.AsSpan(4)));
        Assert.Equal(1UL, BinaryPrimitives.ReadUInt64LittleEndian(replacement.AsSpan(12)));
        Assert.Equal(0UL, BinaryPrimitives.ReadUInt64LittleEndian(replacement.AsSpan(20)));

        var otherOwner = new TestReference();
        otherOwner.BindAcaciaReference(
            EntityBits,
            TableOwnerId + 1,
            TargetReferenceId,
            TargetTypeId,
            LayoutId);
        Assert.Throws<InvalidOperationException>(() =>
            backend.ReplaceWholeReferenceArray("Refs", new[] { otherOwner }));
        Assert.Equal(1, submitCalls);
    }

    [Fact]
    public void ScriptReferenceArrayCanWriteNullWithoutCreatingAGraphTable()
    {
        ScriptReferenceArrayTestScript script = CreateArrayScript();
        using var native = new CollectionNativeBridge
        {
            DynamicBytes = ScriptReferenceWireEncoding.NullCollection.ToArray(),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        ScriptReferenceCapturedMutation? captured = null;
        ScriptReferenceCollectionStorageBackend backend =
            ScriptReferenceCollectionStorageBackend.ForTests(
                script,
                mutation =>
                {
                    captured = mutation;
                    return 0;
                });

        backend.ReplaceWholeReferenceArray<TestReference>("Refs", null);

        Assert.NotNull(captured);
        Assert.Equal(0UL, captured.ExternalTableOwnerId);
        Assert.Empty(captured.Nodes);
        ScriptReferenceCapturedPatch patch = Assert.Single(captured.Patches);
        Assert.Equal(ScriptReferenceWireEncoding.NullCollection, patch.ExpectedPrevious.ToArray());
        Assert.Equal(ScriptReferenceWireEncoding.NullCollection, patch.DetachedReplacement.ToArray());
        Assert.Equal(2, native.ScriptMutationFieldCalls);
    }

    [Fact]
    public void ReferenceArrayStaleSnapshotFailureDoesNotOverwriteNewPayload()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        var target = Attached(TargetReferenceId, TargetTypeId);
        using var native = new CollectionNativeBridge(target)
        {
            DynamicBytes = RidSequence(TargetReferenceId),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        byte[] concurrent = RidSequence(0);
        ScriptReferenceCollectionStorageBackend backend =
            ScriptReferenceCollectionStorageBackend.ForTests(
                owner,
                mutation =>
                {
                    native.DynamicBytes = concurrent;
                    ScriptReferenceCapturedPatch patch = Assert.Single(mutation.Patches);
                    if (!patch.ExpectedPrevious.AsSpan().SequenceEqual(native.DynamicBytes))
                        throw new InvalidOperationException("stale reference-array snapshot");
                    return TableOwnerId;
                });

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            backend.WriteReferenceArrayElement<TestReference>("Refs", 0, null));

        Assert.Contains("stale", error.Message, StringComparison.Ordinal);
        Assert.Equal(concurrent, native.DynamicBytes);
    }

    [Fact]
    public void DynamicStringStaleSnapshotFailureKeepsConcurrentPayload()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        ScriptCollectionCodec<string> codec = ScriptCollectionCodec<string>.CreateValue(13);
        using var native = new CollectionNativeBridge
        {
            DynamicBytes = codec.Encode("before"),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        byte[] concurrent = codec.Encode("concurrent");
        ScriptReferenceCollectionStorageBackend backend =
            ScriptReferenceCollectionStorageBackend.ForTests(
                owner,
                mutation =>
                {
                    native.DynamicBytes = concurrent;
                    ScriptReferenceCapturedPatch patch = Assert.Single(mutation.Patches);
                    if (!patch.ExpectedPrevious.AsSpan().SequenceEqual(native.DynamicBytes))
                        throw new InvalidOperationException("stale dynamic-string snapshot");
                    return TableOwnerId;
                });

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            backend.WriteDynamicValue("Title", "after", codec));
        Assert.Contains("stale", error.Message, StringComparison.Ordinal);
        Assert.Equal(concurrent, native.DynamicBytes);
    }

    [Fact]
    public void ReferenceArrayRuntimeFacadeUsesAttachedBackendAndRejectsCollectedOwner()
    {
        var owner = Attached(OwnerReferenceId, OwnerTypeId);
        var target = Attached(TargetReferenceId, TargetTypeId);
        using var native = new CollectionNativeBridge(target)
        {
            DynamicBytes = RidSequence(TargetReferenceId),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        Assert.Equal(
            1,
            ScriptReferenceRuntime.ReadReferenceObjectArrayLength<TestReference>(
                owner,
                "Refs",
                20,
                null,
                null));
        Assert.Same(
            target,
            ScriptReferenceRuntime.ReadReferenceObjectArrayElement<TestReference>(
                owner,
                "Refs",
                0,
                20,
                null,
                null));
        ScriptReferenceRuntime.WriteReferenceObjectArrayElement<TestReference>(
            owner,
            "Refs",
            0,
            null!,
            20,
            null,
            null);
        Assert.Equal(RidSequence(0), native.DynamicBytes);
        ScriptReferenceRuntime.WriteWholeReferenceObjectArray(
            owner,
            "Refs",
            new[] { target, target },
            20,
            null,
            null);
        Assert.Equal(RidSequence(TargetReferenceId, TargetReferenceId), native.DynamicBytes);
        ScriptReferenceRuntime.WriteWholeReferenceObjectArray<TestReference>(
            owner,
            "Refs",
            null,
            20,
            null,
            null);
        Assert.Equal(ScriptReferenceWireEncoding.NullCollection, native.DynamicBytes);
        Assert.Equal(3, native.ApplyCalls);

        owner.InvalidateAcaciaReference(
            EntityBits,
            TableOwnerId,
            OwnerReferenceId,
            OwnerTypeId,
            LayoutId);
        InvalidOperationException collected = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.ReadReferenceObjectArrayLength<TestReference>(
                owner,
                "Refs",
                20,
                null,
                null));
        Assert.Contains("Collected", collected.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void DualModeListReusesInitializerViewAndTransitionsDetachedAttachedCollected()
    {
        var source = new TestReference();
        var initialScratch = new List<TestReference> { null! };
        var target = Attached(TargetReferenceId, TargetTypeId);
        using var native = new CollectionNativeBridge(target)
        {
            DynamicBytes = RidSequence(TargetReferenceId),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        AcaciaScriptList<TestReference> view =
            ScriptReferenceRuntime.CreateReferenceObjectListView(
                source,
                "Refs",
                20,
                null,
                null,
                initialScratch);
        Assert.Same(
            view,
            ScriptReferenceRuntime.CreateReferenceObjectListView(
                source,
                "Refs",
                20,
                null,
                null,
                new List<TestReference>()));
        Assert.Same(
            initialScratch,
            ScriptReferenceRuntime.GetDetachedReferenceObjectList(source, "Refs", view));
        Assert.Single(view);

        AcaciaScriptList<TestReference> nullView =
            ScriptReferenceRuntime.CreateReferenceObjectListView<TestReference>(
                source,
                "NullRefs",
                20,
                null,
                null,
                managedScratch: null);
        Assert.Throws<NullReferenceException>(() => _ = nullView.Count);
        ScriptReferenceRuntime.WriteReferenceObjectListView(
            source,
            "NullRefs",
            nullView,
            new List<TestReference>());
        Assert.Empty(nullView);
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.CreateReferenceObjectHashSetView(
                source,
                "Refs",
                20,
                null,
                null,
                new HashSet<TestReference>()));

        AcaciaScriptList<TestReference>.Enumerator detachedEnumerator = view.GetEnumerator();
        view.Add(null!);
        Assert.Throws<InvalidOperationException>(() => detachedEnumerator.MoveNext());

        var replacementScratch = new List<TestReference> { null! };
        ScriptReferenceRuntime.WriteReferenceObjectListView(
            source,
            "Refs",
            view,
            replacementScratch);
        Assert.Same(
            replacementScratch,
            ScriptReferenceRuntime.GetDetachedReferenceObjectList(source, "Refs", view));

        AcaciaScriptList<TestReference>.Enumerator transitionEnumerator = view.GetEnumerator();
        source.BindAcaciaReference(
            EntityBits,
            TableOwnerId,
            OwnerReferenceId,
            OwnerTypeId,
            LayoutId);
        Assert.Throws<InvalidOperationException>(() => transitionEnumerator.MoveNext());
        Assert.Same(target, view[0]);
        ScriptReferenceRuntime.ClearReferenceObjectCollectionScratch(source);
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.GetDetachedReferenceObjectList(source, "Refs", view));

        ScriptReferenceRuntime.WriteReferenceObjectListView(
            source,
            "Refs",
            view,
            new List<TestReference> { target, target });
        Assert.Equal(1, native.ApplyCalls);
        Assert.Equal(RidSequence(TargetReferenceId, TargetReferenceId), native.DynamicBytes);

        source.InvalidateAcaciaReference(
            EntityBits,
            TableOwnerId,
            OwnerReferenceId,
            OwnerTypeId,
            LayoutId);
        Assert.Throws<InvalidOperationException>(() => _ = view.Count);
    }

    [Fact]
    public void GeneralizedDualModeViewsUseExactRoleCodecsDetachedAndAttached()
    {
        var source = new TestReference();
        AcaciaScriptList<int> integers = ScriptReferenceRuntime.CreateReferenceObjectListView(
            source,
            "Integers",
            1,
            encodeElement: null,
            decodeElement: null,
            new List<int> { 1, 2 });
        AcaciaScriptList<string> strings = ScriptReferenceRuntime.CreateReferenceObjectListView(
            source,
            "Strings",
            13,
            encodeElement: null,
            decodeElement: null,
            new List<string> { "a" });
        AcaciaScriptList<AssetRef<Asset>> assets =
            ScriptReferenceRuntime.CreateReferenceObjectListView(
                source,
                "Assets",
                17,
                encodeElement: null,
                decodeElement: null,
                new List<AssetRef<Asset>> { default });
        AcaciaScriptList<Node> nodes = ScriptReferenceRuntime.CreateReferenceObjectListView(
            source,
            "Nodes",
            18,
            encodeElement: null,
            decodeElement: null,
            new List<Node> { null! });
        AcaciaScriptList<CollectionTestComponent> components =
            ScriptReferenceRuntime.CreateReferenceObjectListView(
                source,
                "Components",
                18,
                encodeElement: null,
                decodeElement: null,
                new List<CollectionTestComponent> { null! });
        AcaciaScriptList<AggregateKey> aggregates =
            ScriptReferenceRuntime.CreateReferenceObjectListView(
                source,
                "Aggregates",
                ScriptReferenceWireEncoding.DynamicTagAggregate,
                EncodeAggregateKey,
                DecodeAggregateKey,
                new List<AggregateKey> { new(4) });
        AcaciaScriptDictionary<AggregateKey, AggregateKey> dictionary =
            ScriptReferenceRuntime.CreateReferenceObjectDictionaryView(
                source,
                "Map",
                ScriptReferenceWireEncoding.DynamicTagAggregate,
                ScriptReferenceWireEncoding.DynamicTagAggregate,
                EncodeAggregateKey,
                DecodeAggregateKey,
                EncodeAggregateKey,
                DecodeAggregateKey,
                new Dictionary<AggregateKey, AggregateKey>
                {
                    [new AggregateKey(1)] = new AggregateKey(2),
                });
        AcaciaScriptHashSet<AggregateKey> set =
            ScriptReferenceRuntime.CreateReferenceObjectHashSetView(
                source,
                "Set",
                ScriptReferenceWireEncoding.DynamicTagAggregate,
                EncodeAggregateKey,
                DecodeAggregateKey,
                new HashSet<AggregateKey> { new(3) });

        integers.Add(3);
        strings.Add("b");
        Assert.Equal(new[] { 1, 2, 3 }, integers.ToArray());
        Assert.Equal(new[] { "a", "b" }, strings.ToArray());
        Assert.Single(assets);
        Assert.Single(nodes);
        Assert.Single(components);
        Assert.Equal(new AggregateKey(4), Assert.Single(aggregates));
        Assert.Equal(new AggregateKey(2), dictionary[new AggregateKey(1)]);
        Assert.False(set.Add(new AggregateKey(3)));
        Assert.IsAssignableFrom<IScriptCollectionWireComparer>(set.Comparer);

        using var native = new CollectionNativeBridge
        {
            DynamicBytes = IntSequence(7),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);
        source.BindAcaciaReference(
            EntityBits,
            TableOwnerId,
            OwnerReferenceId,
            OwnerTypeId,
            LayoutId);
        Assert.Equal(
            1,
            ScriptReferenceRuntime.ReadReferenceObjectArrayLength<int>(
                source,
                "Numbers",
                1,
                null,
                null));
        Assert.Equal(
            7,
            ScriptReferenceRuntime.ReadReferenceObjectArrayElement<int>(
                source,
                "Numbers",
                0,
                1,
                null,
                null));
        ScriptReferenceRuntime.WriteReferenceObjectArrayElement(
            source,
            "Numbers",
            0,
            6,
            1,
            encodeElement: null,
            decodeElement: null);
        Assert.Equal(IntSequence(6), native.DynamicBytes);
        ScriptReferenceRuntime.WriteWholeReferenceObjectArray(
            source,
            "Numbers",
            new[] { 7, 8 },
            1,
            encodeElement: null,
            decodeElement: null);
        Assert.Equal(IntSequence(7, 8), native.DynamicBytes);
        native.DynamicBytes = IntSequence(7);
        Assert.Equal(7, integers[0]);
        ScriptReferenceRuntime.WriteReferenceObjectListView(
            source,
            "Integers",
            integers,
            new List<int> { 8, 9 });
        Assert.Equal(IntSequence(8, 9), native.DynamicBytes);
        ScriptReferenceRuntime.ClearReferenceObjectCollectionScratch(source);
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.GetDetachedReferenceObjectList(
                source,
                "Strings",
                strings));
    }

    [Fact]
    public async Task DynamicStringFacadeUsesExactMutationAndThreadGuard()
    {
        var source = Attached(OwnerReferenceId, OwnerTypeId);
        ScriptCollectionCodec<string> codec = ScriptCollectionCodec<string>.CreateValue(13);
        using var native = new CollectionNativeBridge
        {
            DynamicBytes = codec.Encode("before"),
        };
        ScriptReferenceRuntime.SetNativeBridgeForTests(native);

        Assert.Equal(
            "before",
            ScriptReferenceRuntime.ReadReferenceObjectDynamicString(source, "Title"));
        ScriptReferenceRuntime.WriteReferenceObjectDynamicString(source, "Title", "after");
        Assert.Equal(codec.Encode("after"), native.DynamicBytes);
        Assert.Equal(1, native.ApplyCalls);

        InvalidOperationException offThread = await Assert.ThrowsAsync<InvalidOperationException>(
            () => Task.Run(() =>
                ScriptReferenceRuntime.ReadReferenceObjectDynamicString(source, "Title")));
        Assert.Contains("script thread", offThread.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void DetachedReferenceHashSetUsesIdentityForMutationCaptureAndVersioning()
    {
        var source = new TestReference();
        var first = new AlwaysEqualReference();
        var second = new AlwaysEqualReference();
        var third = new AlwaysEqualReference();
        AcaciaScriptHashSet<AlwaysEqualReference> view =
            ScriptReferenceRuntime.CreateReferenceObjectHashSetView(
                source,
                "Set",
                20,
                null,
                null,
                new HashSet<AlwaysEqualReference>());

        Assert.True(view.Add(first));
        Assert.True(view.Add(second));
        Assert.Equal(2, view.Count);
        Assert.False(view.Comparer.Equals(first, second));
        HashSet<AlwaysEqualReference>? captured =
            ScriptReferenceRuntime.GetDetachedReferenceObjectHashSet(source, "Set", view);
        Assert.NotNull(captured);
        Assert.IsAssignableFrom<IScriptCollectionWireComparer>(captured.Comparer);
        Assert.False(captured.Comparer.Equals(first, second));
        Assert.Equal(2, captured.Count);

        AcaciaScriptHashSet<AlwaysEqualReference>.Enumerator enumerator = view.GetEnumerator();
        Assert.True(view.Add(third));
        Assert.Throws<InvalidOperationException>(() => enumerator.MoveNext());

        var replacement = new HashSet<AlwaysEqualReference>(ReferenceEqualityComparer.Instance)
        {
            first,
            second,
        };
        ScriptReferenceRuntime.WriteReferenceObjectHashSetView(
            source,
            "Set",
            view,
            replacement);
        captured = ScriptReferenceRuntime.GetDetachedReferenceObjectHashSet(source, "Set", view);
        Assert.Equal(2, captured!.Count);
    }

    [Fact]
    public void AggregateKeyReferenceDictionaryValidatesCodecsAndCapturesExactScratch()
    {
        var source = new TestReference();
        var value = new TestReference();
        var scratch = new Dictionary<AggregateKey, TestReference>
        {
            [new AggregateKey(4)] = value,
        };

        AcaciaScriptDictionary<AggregateKey, TestReference> view =
            ScriptReferenceRuntime.CreateReferenceObjectDictionaryView(
                source,
                "Map",
                ScriptReferenceWireEncoding.DynamicTagAggregate,
                20,
                EncodeAggregateKey,
                DecodeAggregateKey,
                null,
                null,
                scratch);
        Assert.Same(
            view,
            ScriptReferenceRuntime.CreateReferenceObjectDictionaryView(
                source,
                "Map",
                ScriptReferenceWireEncoding.DynamicTagAggregate,
                20,
                EncodeAggregateKey,
                DecodeAggregateKey,
                null,
                null,
                scratch));
        Assert.Same(value, view[new AggregateKey(4)]);
        view[new AggregateKey(9)] = null!;

        Dictionary<AggregateKey, TestReference>? captured =
            ScriptReferenceRuntime.GetDetachedReferenceObjectDictionary(
                source,
                "Map",
                view);
        Assert.NotNull(captured);
        Assert.Equal(2, captured.Count);
        Assert.IsAssignableFrom<IScriptCollectionWireComparer>(captured.Comparer);

        var replacement = new Dictionary<AggregateKey, TestReference>
        {
            [new AggregateKey(12)] = value,
        };
        ScriptReferenceRuntime.WriteReferenceObjectDictionaryView(
            source,
            "Map",
            view,
            replacement);
        captured = ScriptReferenceRuntime.GetDetachedReferenceObjectDictionary(
            source,
            "Map",
            view);
        Assert.Single(captured!);
        Assert.Same(value, captured![new AggregateKey(12)]);

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.CreateReferenceObjectDictionaryView(
                source,
                "Map",
                1,
                20,
                encodeKey: null,
                decodeKey: null,
                encodeValue: null,
                decodeValue: null,
                managedScratch: scratch));
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.CreateReferenceObjectDictionaryView(
                source,
                "MissingCodec",
                ScriptReferenceWireEncoding.DynamicTagAggregate,
                20,
                encodeKey: null,
                decodeKey: null,
                encodeValue: null,
                decodeValue: null,
                managedScratch: scratch));
        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.CreateReferenceObjectDictionaryView(
                source,
                "ScalarWithCodec",
                1,
                20,
                EncodeAggregateKey,
                DecodeAggregateKey,
                null,
                null,
                scratch));
    }

    private static ScriptReferenceCollectionStorageBackend Backend(
        TestReference owner,
        CollectionNativeBridge native)
        => ScriptReferenceCollectionStorageBackend.ForTests(
            owner,
            mutation =>
            {
                ScriptReferenceCapturedPatch patch = Assert.Single(mutation.Patches);
                Assert.Equal(native.DynamicBytes, patch.ExpectedPrevious.ToArray());
                native.Mutations.Add(mutation);
                native.MutationCount++;
                native.TableRevision++;
                if (mutation.Nodes.Length == 0)
                    native.DynamicBytes = patch.DetachedReplacement.ToArray();
                return TableOwnerId;
            });

    private static TestReference Attached(ulong referenceId, ulong typeId)
    {
        var reference = new TestReference();
        reference.BindAcaciaReference(EntityBits, TableOwnerId, referenceId, typeId, LayoutId);
        return reference;
    }

    private static ScriptReferenceArrayTestScript CreateArrayScript()
    {
        ScriptRuntime.RegisterManagedScriptFactory<ScriptReferenceArrayTestScript>(
            ArrayScriptTypeId,
            typeof(ScriptReferenceArrayTestScript).FullName!,
            callbackMask: 0,
            static () => new ScriptReferenceArrayTestScript());
        return new ScriptReferenceArrayTestScript
        {
            Entity = new EntityRef(new Entity { Bits = EntityBits }),
        };
    }

    private static byte[] IntSequence(params int[] values)
    {
        var bytes = new byte[sizeof(int) + values.Length * sizeof(int)];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, values.Length);
        for (int index = 0; index < values.Length; index++)
            BinaryPrimitives.WriteInt32LittleEndian(bytes.AsSpan(sizeof(int) + index * sizeof(int)), values[index]);
        return bytes;
    }

    private static byte[] FloatSequence(params float[] values)
    {
        var bytes = new byte[sizeof(int) + values.Length * sizeof(float)];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, values.Length);
        for (int index = 0; index < values.Length; index++)
            BinaryPrimitives.WriteSingleLittleEndian(bytes.AsSpan(sizeof(int) + index * sizeof(float)), values[index]);
        return bytes;
    }

    private static byte[] IntDictionary(params (int Key, int Value)[] values)
    {
        var bytes = new byte[sizeof(int) + values.Length * sizeof(int) * 2];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, values.Length);
        int offset = sizeof(int);
        foreach ((int key, int value) in values)
        {
            BinaryPrimitives.WriteInt32LittleEndian(bytes.AsSpan(offset), key);
            offset += sizeof(int);
            BinaryPrimitives.WriteInt32LittleEndian(bytes.AsSpan(offset), value);
            offset += sizeof(int);
        }
        return bytes;
    }

    private static byte[] FloatDictionary(float key, int value)
    {
        var bytes = new byte[sizeof(int) * 3];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, 1);
        BinaryPrimitives.WriteSingleLittleEndian(bytes.AsSpan(sizeof(int)), key);
        BinaryPrimitives.WriteInt32LittleEndian(bytes.AsSpan(sizeof(int) * 2), value);
        return bytes;
    }

    private static byte[] RidSequence(params ulong[] values)
    {
        var bytes = new byte[sizeof(int) + values.Length * sizeof(ulong)];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, values.Length);
        for (int index = 0; index < values.Length; index++)
            BinaryPrimitives.WriteUInt64LittleEndian(bytes.AsSpan(sizeof(int) + index * sizeof(ulong)), values[index]);
        return bytes;
    }

    private static byte[] RidDictionary(int key, ulong value)
    {
        var bytes = new byte[sizeof(int) * 2 + sizeof(ulong)];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, 1);
        BinaryPrimitives.WriteInt32LittleEndian(bytes.AsSpan(sizeof(int)), key);
        BinaryPrimitives.WriteUInt64LittleEndian(bytes.AsSpan(sizeof(int) * 2), value);
        return bytes;
    }

    private static byte[] RidAggregateSequence(params (int Number, ulong Rid)[] values)
    {
        const int aggregateLength = sizeof(int) + sizeof(int) + sizeof(ulong);
        var bytes = new byte[sizeof(int) + values.Length * aggregateLength];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, values.Length);
        int offset = sizeof(int);
        foreach ((int number, ulong rid) in values)
        {
            BinaryPrimitives.WriteInt32LittleEndian(
                bytes.AsSpan(offset),
                sizeof(int) + sizeof(ulong));
            BinaryPrimitives.WriteInt32LittleEndian(
                bytes.AsSpan(offset + sizeof(int)),
                number);
            BinaryPrimitives.WriteUInt64LittleEndian(
                bytes.AsSpan(offset + sizeof(int) * 2),
                rid);
            offset += aggregateLength;
        }
        return bytes;
    }

    private static void EncodeRidAggregate(
        AcaciaReferenceValueWriter destination,
        RidAggregateValue value)
    {
        AcaciaScript.AggregateFieldWriter writer =
            AcaciaScript.BeginAggregateReferenceWrite(destination);
        writer.Write(1, value.Number);
        writer.WriteSerializedReference(value.Reference);
        writer.FinishReference();
    }

    private static RidAggregateValue DecodeRidAggregate(
        byte[] payload,
        AcaciaReferenceValueResolver resolver)
    {
        AcaciaScript.AggregateFieldReader reader =
            AcaciaScript.BeginAggregateReferenceRead(payload, resolver);
        int number = reader.Read<int>(1);
        TestReference? reference =
            reader.ReadSerializedReference<TestReference>("Reference");
        reader.Finish();
        return new RidAggregateValue(number, reference);
    }

    private static byte[] EncodeAggregateKey(AggregateKey value)
    {
        var bytes = new byte[sizeof(int) * 2];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, sizeof(int));
        BinaryPrimitives.WriteInt32LittleEndian(bytes.AsSpan(sizeof(int)), value.Value);
        return bytes;
    }

    private static AggregateKey DecodeAggregateKey(byte[] bytes)
        => new(BinaryPrimitives.ReadInt32LittleEndian(bytes.AsSpan(sizeof(int))));

    private class TestReference : IAcaciaReferenceObject
    {
        private ReferenceAttachment _attachment;

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
            => writer.BeginPayload(TargetTypeId, fixedBlobSize: 0, Array.Empty<string>());

        public void ClearAcaciaReferenceScratch()
        {
        }

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
            => _attachment = _attachment.Bind(entityBits, tableOwnerId, referenceId, typeId, layoutId);

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
            => _attachment = _attachment.Invalidate(entityBits, tableOwnerId, referenceId, typeId, layoutId);
    }

    private sealed class AlwaysEqualReference : TestReference
    {
        public override bool Equals(object? obj) => obj is AlwaysEqualReference;

        public override int GetHashCode() => 1;
    }

    private readonly record struct AggregateKey(int Value);

    private readonly record struct RidAggregateValue(
        int Number,
        TestReference? Reference);

    private sealed class CollectionNativeBridge : IScriptReferenceNativeBridge, IDisposable
    {
        private ManagedGCHandle _targetHandle;
        private readonly ScriptReferenceResolvedView _targetView;

        internal byte[] DynamicBytes { get; set; } = ScriptReferenceWireEncoding.NullCollection.ToArray();
        internal ulong TableRevision { get; set; } = 1;
        internal int MutationCount { get; set; }
        internal int ScriptMutationFieldCalls { get; private set; }
        internal int ApplyCalls { get; private set; }
        internal List<ScriptReferenceCapturedMutation> Mutations { get; } = new();
        internal ScriptReferenceResolveRequest LastResolveRequest { get; private set; }

        internal CollectionNativeBridge(TestReference? target = null)
        {
            if (target is null)
                return;
            _targetHandle = ManagedGCHandle.Alloc(target);
            _targetView = new ScriptReferenceResolvedView(
                TableOwnerId,
                TargetReferenceId,
                TargetTypeId,
                LayoutId,
                HandleValue(_targetHandle),
                typeof(TestReference).FullName);
        }

        public string? TakeLastErrorDetail() => null;

        public StatusCode Resolve(
            ScriptReferenceResolveRequest request,
            out ScriptReferenceResolvedView view)
        {
            LastResolveRequest = request;
            view = request.TargetReferenceId == 0 ? default : _targetView;
            return StatusCode.Ok;
        }

        public StatusCode TryInstallGcHandle(
            ulong entityBits,
            ScriptReferenceResolvedView view,
            ulong candidateGcHandle,
            out ulong winnerGcHandle)
        {
            winnerGcHandle = view.GcHandle;
            return StatusCode.Ok;
        }

        public StatusCode GetScriptMutationField(
            ulong entityBits,
            ulong scriptTypeId,
            string fieldName,
            byte[]? destination,
            out int requiredLength)
        {
            ScriptMutationFieldCalls++;
            requiredLength = DynamicBytes.Length;
            if (destination is not null)
                DynamicBytes.CopyTo(destination, 0);
            return StatusCode.Ok;
        }

        public StatusCode GetTableRevision(
            ulong entityBits,
            ulong tableOwnerId,
            out ulong revision)
        {
            revision = TableRevision;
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
            requiredLength = DynamicBytes.Length;
            if (destination is not null)
                DynamicBytes.CopyTo(destination, 0);
            return StatusCode.Ok;
        }

        public StatusCode SetDynamicField(
            ReferenceAttachment attachment,
            string fieldName,
            ReadOnlySpan<byte> value)
            => StatusCode.InternalError;

        public StatusCode ApplyMutation(
            ScriptReferenceMutationSource source,
            ScriptReferenceCapturedMutation mutation,
            out ScriptReferenceMutationResult? result)
        {
            ApplyCalls++;
            if (mutation.Nodes.Length != 0)
            {
                result = null;
                return StatusCode.InternalError;
            }
            ScriptReferenceCapturedPatch patch = mutation.Patches.Single();
            if (!patch.ExpectedPrevious.AsSpan().SequenceEqual(DynamicBytes))
            {
                result = null;
                return StatusCode.InvalidArgument;
            }
            byte[] replacement = patch.DetachedReplacement.ToArray();
            if (replacement.Length >= sizeof(int))
            {
                int count = BinaryPrimitives.ReadInt32LittleEndian(replacement);
                if (count >= 0 && replacement.Length == sizeof(int) + count * sizeof(ulong))
                {
                    for (int index = 0; index < count; index++)
                    {
                        int offset = sizeof(int) + index * sizeof(ulong);
                        ulong edge = BinaryPrimitives.ReadUInt64LittleEndian(replacement.AsSpan(offset));
                        if ((edge & ScriptReferenceGraphCapture.AttachedReferenceMarker) != 0)
                        {
                            BinaryPrimitives.WriteUInt64LittleEndian(
                                replacement.AsSpan(offset),
                                edge & ReferenceAttachment.MaxReferenceId);
                        }
                    }
                }
            }
            DynamicBytes = replacement;
            TableRevision++;
            var token = new ScriptReferenceMutationToken(
                TableOwnerId,
                TableRevision,
                source.OwnerTypeId,
                source.ReferenceId,
                PrePayloadFingerprintLow: 1,
                PrePayloadFingerprintHigh: 2,
                PostPayloadFingerprintLow: 3,
                PostPayloadFingerprintHigh: 4,
                FirstReferenceId: 0,
                NodeCount: 0,
                source.OwnerKind,
                Flags: 0);
            result = new ScriptReferenceMutationResult(
                token,
                Array.Empty<ScriptReferenceAdoptedIdentity>());
            return StatusCode.Ok;
        }

        public StatusCode RollbackMutation(
            ScriptReferenceMutationSource source,
            ScriptReferenceCapturedMutation mutation,
            ScriptReferenceMutationToken token,
            out ScriptReferenceCollectedIdentity[] collected)
        {
            collected = Array.Empty<ScriptReferenceCollectedIdentity>();
            return StatusCode.InternalError;
        }

        public StatusCode Collect(
            ulong entityBits,
            ulong tableOwnerId,
            out ScriptReferenceCollectedIdentity[] collected)
        {
            collected = Array.Empty<ScriptReferenceCollectedIdentity>();
            return StatusCode.Ok;
        }

        public void Dispose()
        {
            if (_targetHandle.IsAllocated)
                _targetHandle.Free();
        }

        private static ulong HandleValue(ManagedGCHandle handle)
            => unchecked((ulong)ManagedGCHandle.ToIntPtr(handle).ToInt64());
    }
}

internal sealed class ScriptReferenceArrayTestScript : AcaciaScript
{
}

internal sealed class CollectionTestComponent : Component
{
}
