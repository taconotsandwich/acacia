using System.Buffers.Binary;
using System.Collections.Immutable;
using System.Text;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal sealed class ScriptReferenceMutationWriter
{
    private readonly ScriptReferenceGraphCapture _graph;
    private readonly ulong _entityBits;
    private readonly ulong _requiredTableOwnerId;
    private readonly Dictionary<uint, PendingPatch> _patches = new();
    private bool _finished;

    internal ScriptReferenceMutationWriter(
        ulong entityBits,
        ulong requiredTableOwnerId)
    {
        _entityBits = entityBits;
        _requiredTableOwnerId = requiredTableOwnerId;
        _graph = new ScriptReferenceGraphCapture(entityBits, requiredTableOwnerId);
    }

    internal void AddReferencePatch(
        uint fieldId,
        string fieldName,
        int fixedOffset,
        ulong expectedPreviousReferenceId,
        object? replacement)
    {
        if (expectedPreviousReferenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new ArgumentOutOfRangeException(
                nameof(expectedPreviousReferenceId),
                $"Expected RID {expectedPreviousReferenceId} exceeds the supported reference ID range.");
        }

        Span<byte> expectedPrevious = stackalloc byte[sizeof(ulong)];
        BinaryPrimitives.WriteUInt64LittleEndian(expectedPrevious, expectedPreviousReferenceId);
        AddPatch(
            fieldId,
            fieldName,
            expectedPrevious,
            valueWriter => valueWriter.WriteReference(replacement),
            fixedOffset);
    }

    internal void AddPatch(
        uint fieldId,
        string fieldName,
        ReadOnlySpan<byte> expectedPrevious,
        Action<AcaciaReferenceValueWriter> writeDetachedReplacement,
        int fixedOffset = -1)
    {
        ThrowIfFinished();
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        if (fixedOffset < -1)
            throw new ArgumentOutOfRangeException(nameof(fixedOffset));
        ValidateFieldName(fieldName);
        ArgumentNullException.ThrowIfNull(writeDetachedReplacement);
        if (_patches.ContainsKey(fieldId))
            throw new InvalidOperationException($"Serialized field '{fieldName}' was patched more than once.");

        _patches.Add(
            fieldId,
            new PendingPatch(
                fieldId,
                fieldName,
                fixedOffset,
                ImmutableArray.CreateRange(expectedPrevious.ToArray()),
                writeDetachedReplacement));
    }

    internal ScriptReferenceCapturedMutation Finish()
    {
        ThrowIfFinished();
        if (_patches.Count == 0)
            throw new InvalidOperationException("A reference owner mutation must contain at least one field patch.");
        _finished = true;

        PendingPatch[] ordered = _patches.Values
            .OrderBy(static patch => patch.FieldId)
            .ToArray();
        var patches = ImmutableArray.CreateBuilder<ScriptReferenceCapturedPatch>(ordered.Length);
        foreach (PendingPatch pending in ordered)
        {
            var valueWriter = new AcaciaReferenceValueWriter(_graph);
            pending.WriteDetachedReplacement(valueWriter);
            patches.Add(
                new ScriptReferenceCapturedPatch(
                    pending.FieldId,
                    pending.FieldName,
                    pending.FixedOffset,
                    pending.ExpectedPrevious,
                    valueWriter.Finish()));
        }

        ulong externalTableOwnerId = _graph.ExternalTableOwnerId;
        ScriptReferenceCapturedNode[] nodes = _graph.FinishNodes();
        var immutableNodes =
            ImmutableArray.CreateBuilder<ScriptReferenceCapturedMutationNode>(nodes.Length);
        foreach (ScriptReferenceCapturedNode node in nodes)
        {
            var dynamicFields =
                ImmutableArray.CreateBuilder<ScriptReferenceCapturedMutationField>(
                    node.DynamicFields.Length);
            foreach (ScriptReferenceCapturedDynamicField field in node.DynamicFields)
            {
                dynamicFields.Add(
                    new ScriptReferenceCapturedMutationField(
                        field.FieldId,
                        field.FieldName,
                        ImmutableArray.CreateRange(field.Data)));
            }
            immutableNodes.Add(
                new ScriptReferenceCapturedMutationNode(
                    node.LocalReferenceId,
                    node.Reference,
                    node.ConcreteTypeId,
                    ImmutableArray.CreateRange(node.FixedBlob),
                    dynamicFields.MoveToImmutable()));
        }
        return new ScriptReferenceCapturedMutation(
            _entityBits,
            _requiredTableOwnerId,
            externalTableOwnerId,
            patches.MoveToImmutable(),
            immutableNodes.MoveToImmutable());
    }

    private static void ValidateFieldName(string fieldName)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        try
        {
            _ = ScriptReferenceWireEncoding.StrictUtf8.GetByteCount(fieldName);
        }
        catch (EncoderFallbackException error)
        {
            throw new ArgumentException(
                "A serialized field name must contain valid Unicode.",
                nameof(fieldName),
                error);
        }
    }

    private void ThrowIfFinished()
    {
        if (_finished)
            throw new InvalidOperationException("A finished reference owner mutation cannot be modified.");
    }

    private sealed record PendingPatch(
        uint FieldId,
        string FieldName,
        int FixedOffset,
        ImmutableArray<byte> ExpectedPrevious,
        Action<AcaciaReferenceValueWriter> WriteDetachedReplacement);
}

internal sealed class ScriptReferenceCapturedPatch
{
    internal ScriptReferenceCapturedPatch(
        uint fieldId,
        string fieldName,
        int fixedOffset,
        ImmutableArray<byte> expectedPrevious,
        ReadOnlySpan<byte> detachedReplacement)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        FieldId = fieldId;
        FieldName = fieldName;
        FixedOffset = fixedOffset;
        ExpectedPrevious = expectedPrevious;
        DetachedReplacement = ImmutableArray.CreateRange(detachedReplacement.ToArray());
    }

    internal uint FieldId { get; }

    internal string FieldName { get; }

    internal int FixedOffset { get; }

    internal ImmutableArray<byte> ExpectedPrevious { get; }

    internal ImmutableArray<byte> DetachedReplacement { get; }
}

internal sealed class ScriptReferenceCapturedMutation
{
    internal ScriptReferenceCapturedMutation(
        ulong entityBits,
        ulong requiredTableOwnerId,
        ulong externalTableOwnerId,
        ImmutableArray<ScriptReferenceCapturedPatch> patches,
        ImmutableArray<ScriptReferenceCapturedMutationNode> nodes)
    {
        EntityBits = entityBits;
        RequiredTableOwnerId = requiredTableOwnerId;
        ExternalTableOwnerId = externalTableOwnerId;
        Patches = patches;
        Nodes = nodes;
    }

    internal ulong EntityBits { get; }

    internal ulong RequiredTableOwnerId { get; }

    internal ulong ExternalTableOwnerId { get; }

    internal ImmutableArray<ScriptReferenceCapturedPatch> Patches { get; }

    internal ImmutableArray<ScriptReferenceCapturedMutationNode> Nodes { get; }
}

internal sealed record ScriptReferenceCapturedMutationField(
    uint FieldId,
    string FieldName,
    ImmutableArray<byte> Data);

internal sealed record ScriptReferenceCapturedMutationNode(
    int LocalReferenceId,
    IAcaciaReferenceObject Reference,
    ulong ConcreteTypeId,
    ImmutableArray<byte> FixedBlob,
    ImmutableArray<ScriptReferenceCapturedMutationField> DynamicFields);
