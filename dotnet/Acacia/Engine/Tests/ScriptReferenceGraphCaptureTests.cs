using System.Buffers.Binary;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptReferenceGraphCaptureTests
{
    private const ulong EntityBits = 0x0000_0002_0000_0001;
    private const ulong TableOwnerId = 41;
    private const ulong TypeId = 0xDEAD_BEEF_0123_4567;
    private const ulong LayoutId = 71;

    [Fact]
    public void Capture_AssignsLocalIdsBeforeRecursingForCycles()
    {
        var first = new GraphReference(TypeId);
        var second = new GraphReference(TypeId + 1);
        first.First = second;
        second.First = first;

        ScriptReferenceCapturedGraph graph =
            new ScriptReferenceGraphCapture(EntityBits, requiredTableOwnerId: 0).Capture(first);

        Assert.Equal(1UL, graph.EncodedRoot);
        Assert.Equal(2, graph.Nodes.Length);
        Assert.Same(first, graph.Nodes[0].Reference);
        Assert.Same(second, graph.Nodes[1].Reference);
        Assert.Equal(2UL, ReadRid(graph.Nodes[0].FixedBlob, 8));
        Assert.Equal(1UL, ReadRid(graph.Nodes[1].FixedBlob, 8));
    }

    [Fact]
    public void Capture_PreservesSharingByObjectIdentity()
    {
        var root = new GraphReference(TypeId);
        var shared = new GraphReference(TypeId + 1);
        root.First = shared;
        root.Second = shared;

        ScriptReferenceCapturedGraph graph =
            new ScriptReferenceGraphCapture(EntityBits, requiredTableOwnerId: 0).Capture(root);

        Assert.Equal(2, graph.Nodes.Length);
        Assert.Equal(2UL, ReadRid(graph.Nodes[0].FixedBlob, 8));
        Assert.Equal(2UL, ReadRid(graph.Nodes[0].FixedBlob, 16));
    }

    [Fact]
    public void Capture_EncodesOnlyExactDestinationAttachedReferences()
    {
        var root = new GraphReference(TypeId);
        var attached = new GraphReference(TypeId + 1);
        attached.BindAcaciaReference(EntityBits, TableOwnerId, 19, TypeId + 1, LayoutId);
        root.First = attached;

        ScriptReferenceCapturedGraph graph =
            new ScriptReferenceGraphCapture(EntityBits, TableOwnerId).Capture(root);

        Assert.Equal(TableOwnerId, graph.ExternalTableOwnerId);
        Assert.Equal(
            ScriptReferenceGraphCapture.AttachedReferenceMarker | 19,
            ReadRid(graph.Nodes[0].FixedBlob, 8));

        Assert.Throws<InvalidOperationException>(() =>
            new ScriptReferenceGraphCapture(EntityBits, TableOwnerId + 1).Capture(root));
        Assert.Throws<InvalidOperationException>(() =>
            new ScriptReferenceGraphCapture(EntityBits + 1, TableOwnerId).Capture(root));
    }

    [Fact]
    public void Capture_RejectsCollectedReferences()
    {
        var root = new GraphReference(TypeId);
        var collected = new GraphReference(TypeId + 1);
        collected.BindAcaciaReference(EntityBits, TableOwnerId, 19, TypeId + 1, LayoutId);
        collected.InvalidateAcaciaReference(EntityBits, TableOwnerId, 19, TypeId + 1, LayoutId);
        root.First = collected;

        Assert.Throws<InvalidOperationException>(() =>
            new ScriptReferenceGraphCapture(EntityBits, TableOwnerId).Capture(root));
    }

    [Fact]
    public void Capture_SortsSetAndDictionaryByExactSerializedBytes()
    {
        var first = new GraphReference(TypeId);
        first.SetValues.UnionWith([9, 1, 5]);
        first.MapValues.Add(9, 90);
        first.MapValues.Add(1, 10);
        first.MapValues.Add(5, 50);

        var second = new GraphReference(TypeId);
        second.SetValues.UnionWith([5, 9, 1]);
        second.MapValues.Add(5, 50);
        second.MapValues.Add(9, 90);
        second.MapValues.Add(1, 10);

        ScriptReferenceCapturedNode firstNode =
            new ScriptReferenceGraphCapture(EntityBits, 0).Capture(first).Nodes[0];
        ScriptReferenceCapturedNode secondNode =
            new ScriptReferenceGraphCapture(EntityBits, 0).Capture(second).Nodes[0];

        Assert.Equal(new uint[] { 4, 5, 6 }, firstNode.DynamicFields.Select(static field => field.FieldId));
        Assert.Equal(firstNode.DynamicFields[0].Data, secondNode.DynamicFields[0].Data);
        Assert.Equal(firstNode.DynamicFields[1].Data, secondNode.DynamicFields[1].Data);
    }

    [Fact]
    public void Capture_VisitsDictionaryReferenceValuesInSerializedKeyOrder()
    {
        var first = new DictionaryGraphReference(TypeId);
        first.Values.Add(9, new GraphReference(TypeId + 2));
        first.Values.Add(1, new GraphReference(TypeId + 1));
        var second = new DictionaryGraphReference(TypeId);
        second.Values.Add(1, new GraphReference(TypeId + 1));
        second.Values.Add(9, new GraphReference(TypeId + 2));

        ScriptReferenceCapturedGraph firstGraph =
            new ScriptReferenceGraphCapture(EntityBits, 0).Capture(first);
        ScriptReferenceCapturedGraph secondGraph =
            new ScriptReferenceGraphCapture(EntityBits, 0).Capture(second);

        Assert.Equal(
            new[] { TypeId, TypeId + 1, TypeId + 2 },
            firstGraph.Nodes.Select(static node => node.ConcreteTypeId));
        Assert.Equal(
            firstGraph.Nodes.Select(static node => node.ConcreteTypeId),
            secondGraph.Nodes.Select(static node => node.ConcreteTypeId));
        Assert.Equal(
            firstGraph.Nodes[0].DynamicFields[0].Data,
            secondGraph.Nodes[0].DynamicFields[0].Data);
    }

    [Fact]
    public void Capture_PreservesNegativeZeroAndDistinctNanPayloadBits()
    {
        var negativeZero = new GraphReference(TypeId)
        {
            Scalar = BitConverter.UInt32BitsToSingle(0x8000_0000),
        };
        var firstNan = new GraphReference(TypeId)
        {
            Scalar = BitConverter.UInt32BitsToSingle(0x7FC0_0001),
        };
        var secondNan = new GraphReference(TypeId)
        {
            Scalar = BitConverter.UInt32BitsToSingle(0x7FC0_0002),
        };

        byte[] negativeZeroBlob =
            new ScriptReferenceGraphCapture(EntityBits, 0).Capture(negativeZero).Nodes[0].FixedBlob;
        byte[] firstNanBlob =
            new ScriptReferenceGraphCapture(EntityBits, 0).Capture(firstNan).Nodes[0].FixedBlob;
        byte[] secondNanBlob =
            new ScriptReferenceGraphCapture(EntityBits, 0).Capture(secondNan).Nodes[0].FixedBlob;

        Assert.Equal(0x8000_0000U, BinaryPrimitives.ReadUInt32LittleEndian(negativeZeroBlob));
        Assert.Equal(0x7FC0_0001U, BinaryPrimitives.ReadUInt32LittleEndian(firstNanBlob));
        Assert.Equal(0x7FC0_0002U, BinaryPrimitives.ReadUInt32LittleEndian(secondNanBlob));
    }

    [Fact]
    public void MutationCapture_UsesOneSortedUnionGraphAcrossCyclicPatches()
    {
        var first = new GraphReference(TypeId);
        var second = new GraphReference(TypeId + 1);
        first.First = second;
        second.First = first;
        var writer = new ScriptReferenceMutationWriter(EntityBits, requiredTableOwnerId: 0);

        writer.AddReferencePatch(2, "Zulu", -1, expectedPreviousReferenceId: 31, first);
        writer.AddReferencePatch(1, "Alpha", -1, expectedPreviousReferenceId: 17, second);
        ScriptReferenceCapturedMutation mutation = writer.Finish();

        Assert.Equal(new uint[] { 1, 2 }, mutation.Patches.Select(static patch => patch.FieldId));
        Assert.Equal(new[] { "Alpha", "Zulu" }, mutation.Patches.Select(static patch => patch.FieldName));
        Assert.Equal(17UL, ReadRid(mutation.Patches[0].ExpectedPrevious));
        Assert.Equal(31UL, ReadRid(mutation.Patches[1].ExpectedPrevious));
        Assert.Equal(1UL, ReadRid(mutation.Patches[0].DetachedReplacement));
        Assert.Equal(2UL, ReadRid(mutation.Patches[1].DetachedReplacement));
        Assert.Equal(2, mutation.Nodes.Length);
        Assert.Same(second, mutation.Nodes[0].Reference);
        Assert.Same(first, mutation.Nodes[1].Reference);
        Assert.Equal(2UL, ReadRid(mutation.Nodes[0].FixedBlob, 8));
        Assert.Equal(1UL, ReadRid(mutation.Nodes[1].FixedBlob, 8));
    }

    [Fact]
    public void MutationCapture_IsIndependentOfPatchInsertionOrder()
    {
        ScriptReferenceCapturedMutation Capture(bool reverse)
        {
            var first = new GraphReference(TypeId);
            var second = new GraphReference(TypeId + 1);
            first.First = second;
            second.First = first;
            var writer = new ScriptReferenceMutationWriter(EntityBits, requiredTableOwnerId: 0);
            if (reverse)
            {
                writer.AddReferencePatch(2, "Zulu", -1, 31, first);
                writer.AddReferencePatch(1, "Alpha", -1, 17, second);
            }
            else
            {
                writer.AddReferencePatch(1, "Alpha", -1, 17, second);
                writer.AddReferencePatch(2, "Zulu", -1, 31, first);
            }
            return writer.Finish();
        }

        ScriptReferenceCapturedMutation firstMutation = Capture(reverse: false);
        ScriptReferenceCapturedMutation secondMutation = Capture(reverse: true);

        Assert.Equal(
            firstMutation.Patches.Select(static patch => patch.DetachedReplacement.ToArray()),
            secondMutation.Patches.Select(static patch => patch.DetachedReplacement.ToArray()),
            ByteArrayEqualityComparer.Instance);
        Assert.Equal(
            firstMutation.Nodes.Select(static node => node.ConcreteTypeId),
            secondMutation.Nodes.Select(static node => node.ConcreteTypeId));
        Assert.Equal(
            firstMutation.Nodes.Select(static node => node.FixedBlob.ToArray()),
            secondMutation.Nodes.Select(static node => node.FixedBlob.ToArray()),
            ByteArrayEqualityComparer.Instance);
    }

    [Fact]
    public void MutationCapture_AllowsAttachedAndNullOnlyZeroNodePatches()
    {
        var attached = new GraphReference(TypeId);
        attached.BindAcaciaReference(EntityBits, TableOwnerId, 19, TypeId, LayoutId);
        var writer = new ScriptReferenceMutationWriter(EntityBits, TableOwnerId);
        writer.AddReferencePatch(1, "Null", -1, expectedPreviousReferenceId: 7, replacement: null);
        writer.AddReferencePatch(2, "Target", -1, expectedPreviousReferenceId: 0, attached);

        ScriptReferenceCapturedMutation mutation = writer.Finish();

        Assert.Empty(mutation.Nodes);
        Assert.Equal(TableOwnerId, mutation.ExternalTableOwnerId);
        Assert.Equal(0UL, ReadRid(mutation.Patches[0].DetachedReplacement));
        Assert.Equal(
            ScriptReferenceGraphCapture.AttachedReferenceMarker | 19,
            ReadRid(mutation.Patches[1].DetachedReplacement));

        var nullOnlyWriter = new ScriptReferenceMutationWriter(EntityBits, requiredTableOwnerId: 0);
        nullOnlyWriter.AddReferencePatch(
            1,
            "Only",
            -1,
            expectedPreviousReferenceId: 0,
            replacement: null);
        ScriptReferenceCapturedMutation nullOnly = nullOnlyWriter.Finish();
        Assert.Empty(nullOnly.Nodes);
        Assert.Equal(0UL, nullOnly.ExternalTableOwnerId);
        Assert.Equal(0UL, ReadRid(nullOnly.Patches[0].DetachedReplacement));
    }

    [Fact]
    public void MutationCapture_EnforcesExactAttachedEntityAndTableOwner()
    {
        var wrongEntity = new GraphReference(TypeId);
        wrongEntity.BindAcaciaReference(EntityBits + 1, TableOwnerId, 19, TypeId, LayoutId);
        var wrongEntityWriter = new ScriptReferenceMutationWriter(EntityBits, TableOwnerId);
        wrongEntityWriter.AddReferencePatch(1, "Target", -1, 0, wrongEntity);
        Assert.Throws<InvalidOperationException>(() => wrongEntityWriter.Finish());

        var firstOwner = new GraphReference(TypeId);
        firstOwner.BindAcaciaReference(EntityBits, TableOwnerId, 19, TypeId, LayoutId);
        var secondOwner = new GraphReference(TypeId);
        secondOwner.BindAcaciaReference(EntityBits, TableOwnerId + 1, 20, TypeId, LayoutId);
        var mixedOwnerWriter = new ScriptReferenceMutationWriter(EntityBits, requiredTableOwnerId: 0);
        mixedOwnerWriter.AddReferencePatch(1, "Alpha", -1, 0, firstOwner);
        mixedOwnerWriter.AddReferencePatch(2, "Zulu", -1, 0, secondOwner);
        Assert.Throws<InvalidOperationException>(() => mixedOwnerWriter.Finish());
    }

    [Fact]
    public void MutationWriter_RejectsDuplicateFieldsAndCopiesExpectedBytes()
    {
        byte[] expected = [1, 2, 3, 4];
        var writer = new ScriptReferenceMutationWriter(EntityBits, requiredTableOwnerId: 0);
        writer.AddPatch(
            1,
            "Value",
            expected,
            static valueWriter =>
                valueWriter.WriteUnmanaged(29, ScriptReferenceWireEncoding.FixedTagI32));
        expected[0] = 99;

        Assert.Throws<InvalidOperationException>(() =>
            writer.AddReferencePatch(
                1,
                "Value",
                -1,
                expectedPreviousReferenceId: 0,
                replacement: null));

        ScriptReferenceCapturedMutation mutation = writer.Finish();
        Assert.Equal(new byte[] { 1, 2, 3, 4 }, mutation.Patches[0].ExpectedPrevious.ToArray());
        Assert.Equal(29, BinaryPrimitives.ReadInt32LittleEndian(mutation.Patches[0].DetachedReplacement.AsSpan()));
        Assert.Throws<InvalidOperationException>(() => writer.Finish());
        Assert.Throws<InvalidOperationException>(() =>
            writer.AddReferencePatch(
                2,
                "Another",
                -1,
                expectedPreviousReferenceId: 0,
                replacement: null));

        var empty = new ScriptReferenceMutationWriter(EntityBits, requiredTableOwnerId: 0);
        Assert.Throws<InvalidOperationException>(() => empty.Finish());
    }

    [Fact]
    public void Writer_RejectsDuplicateBeginOverlapsAndMissingDynamicKeys()
    {
        var duplicateBegin = new InvalidCaptureReference(static writer =>
        {
            writer.BeginPayload(TypeId, 0, [], []);
            writer.BeginPayload(TypeId, 0, [], []);
        });
        var overlap = new InvalidCaptureReference(static writer =>
        {
            writer.BeginPayload(TypeId, 4, [], []);
            writer.WriteFixedValue(0, 1, ScriptReferenceWireEncoding.FixedTagI32);
            writer.WriteFixedValue(0, 2, ScriptReferenceWireEncoding.FixedTagI32);
        });
        var missing = new InvalidCaptureReference(static writer =>
            writer.BeginPayload(TypeId, 0, [1], ["Name"]));

        Assert.Throws<InvalidOperationException>(() =>
            new ScriptReferenceGraphCapture(EntityBits, 0).Capture(duplicateBegin));
        Assert.Throws<InvalidOperationException>(() =>
            new ScriptReferenceGraphCapture(EntityBits, 0).Capture(overlap));
        Assert.Throws<InvalidOperationException>(() =>
            new ScriptReferenceGraphCapture(EntityBits, 0).Capture(missing));
    }

    private static ulong ReadRid(byte[] blob, int offset) =>
        BinaryPrimitives.ReadUInt64LittleEndian(blob.AsSpan(offset, sizeof(ulong)));

    private static ulong ReadRid(System.Collections.Immutable.ImmutableArray<byte> bytes) =>
        BinaryPrimitives.ReadUInt64LittleEndian(bytes.AsSpan());

    private static ulong ReadRid(
        System.Collections.Immutable.ImmutableArray<byte> bytes,
        int offset) =>
        BinaryPrimitives.ReadUInt64LittleEndian(bytes.AsSpan(offset, sizeof(ulong)));

    private class GraphReference : IAcaciaReferenceObject
    {
        private readonly ulong _typeId;
        private ReferenceAttachment _attachment;

        internal GraphReference(ulong typeId)
        {
            _typeId = typeId;
        }

        internal float Scalar { get; set; }
        internal object? First { get; set; }
        internal object? Second { get; set; }
        internal HashSet<int> SetValues { get; } = new();
        internal Dictionary<int, int> MapValues { get; } = new();

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        public ulong AcaciaReferenceTypeId => _typeId;

        public ulong AcaciaReferenceLayoutId => LayoutId;

        public virtual void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
        {
            writer.BeginPayload(_typeId, 24, [4, 5, 6], ["Map", "Set", "Text"]);
            writer.WriteFixedValue(0, Scalar, ScriptReferenceWireEncoding.FixedTagF32);
            writer.WriteFixedReference(8, First);
            writer.WriteFixedReference(16, Second);
            writer.WriteDynamicDictionary(
                4,
                "Map",
                MapValues,
                static (valueWriter, value) =>
                    valueWriter.WriteUnmanaged(value, ScriptReferenceWireEncoding.FixedTagI32),
                static (valueWriter, value) =>
                    valueWriter.WriteUnmanaged(value, ScriptReferenceWireEncoding.FixedTagI32));
            writer.WriteDynamicSet(
                5,
                "Set",
                SetValues,
                static (valueWriter, value) =>
                    valueWriter.WriteUnmanaged(value, ScriptReferenceWireEncoding.FixedTagI32));
            writer.WriteDynamicString(6, "Text", null);
        }

        public void ClearAcaciaReferenceScratch()
        {
            First = null;
            Second = null;
            SetValues.Clear();
            MapValues.Clear();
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
            _attachment = _attachment.Invalidate(entityBits, tableOwnerId, referenceId, typeId, layoutId);
        }
    }

    private sealed class InvalidCaptureReference : GraphReference
    {
        private readonly Action<AcaciaReferencePayloadWriter> _capture;

        internal InvalidCaptureReference(Action<AcaciaReferencePayloadWriter> capture)
            : base(TypeId)
        {
            _capture = capture;
        }

        public override void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) =>
            _capture(writer);
    }

    private sealed class DictionaryGraphReference : GraphReference
    {
        private readonly ulong _typeId;

        internal DictionaryGraphReference(ulong typeId)
            : base(typeId)
        {
            _typeId = typeId;
        }

        internal Dictionary<int, object> Values { get; } = new();

        public override void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
        {
            writer.BeginPayload(_typeId, 0, [1], ["Map"]);
            writer.WriteDynamicDictionary(
                1,
                "Map",
                Values,
                static (valueWriter, value) =>
                    valueWriter.WriteUnmanaged(value, ScriptReferenceWireEncoding.FixedTagI32),
                static (valueWriter, value) => valueWriter.WriteReference(value));
        }
    }

    private sealed class ByteArrayEqualityComparer : IEqualityComparer<byte[]>
    {
        internal static ByteArrayEqualityComparer Instance { get; } = new();

        public bool Equals(byte[]? left, byte[]? right) =>
            left is not null && right is not null && left.AsSpan().SequenceEqual(right);

        public int GetHashCode(byte[] value)
        {
            var hash = new HashCode();
            foreach (byte item in value)
                hash.Add(item);
            return hash.ToHashCode();
        }
    }
}
