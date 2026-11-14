using System.Runtime.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal sealed class ScriptReferenceGraphCapture
{
    internal const ulong AttachedReferenceMarker = 1UL << 63;

    private readonly ulong _entityBits;
    private readonly ulong _requiredTableOwnerId;
    private readonly Dictionary<IAcaciaReferenceObject, int> _localIds =
        new(ReferenceObjectIdentityComparer.Instance);
    private readonly List<ScriptReferenceCapturedNode?> _nodes = new();
    private ulong _externalTableOwnerId;
    private bool _finished;

    internal ScriptReferenceGraphCapture(
        ulong entityBits,
        ulong requiredTableOwnerId)
    {
        if (entityBits == 0)
            throw new ArgumentOutOfRangeException(nameof(entityBits), "A reference graph destination needs a non-zero entity.");
        _entityBits = entityBits;
        _requiredTableOwnerId = requiredTableOwnerId;
        _externalTableOwnerId = requiredTableOwnerId;
    }

    internal ScriptReferenceCapturedGraph Capture(object root)
    {
        ArgumentNullException.ThrowIfNull(root);
        ulong encodedRoot = EncodeReference(root);
        if ((encodedRoot & AttachedReferenceMarker) != 0)
        {
            throw new InvalidOperationException(
                "A graph adoption root must be detached; already-attached roots use direct RID assignment.");
        }
        if (encodedRoot == 0)
            throw new InvalidOperationException("A graph adoption root cannot be null.");
        return new ScriptReferenceCapturedGraph(
            encodedRoot,
            _externalTableOwnerId,
            FinishNodes());
    }

    internal ulong EncodeReference(object? value)
    {
        ThrowIfFinished();
        value = ScriptReferenceRuntime.StoredReferenceValue(value);
        if (value is null)
            return 0;
        if (value is not IAcaciaReferenceObject reference)
        {
            throw new InvalidOperationException(
                "A serialized reference value was not processed by the Acacia reference weaver.");
        }

        ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
        switch (attachment.State)
        {
            case ReferenceAttachmentState.Detached:
                return CaptureDetached(reference);
            case ReferenceAttachmentState.Attached:
                return EncodeAttached(attachment);
            case ReferenceAttachmentState.Collected:
                throw new InvalidOperationException(
                    $"Collected RID {attachment.ReferenceId} cannot be assigned to another serialized reference field.");
            default:
                throw new InvalidOperationException(
                    $"Unknown reference attachment state {attachment.State}.");
        }
    }

    internal ulong ExternalTableOwnerId
    {
        get
        {
            ThrowIfFinished();
            return _externalTableOwnerId;
        }
    }

    internal ScriptReferenceCapturedNode[] FinishNodes()
    {
        ThrowIfFinished();
        if (_nodes.Any(static node => node is null))
            throw new InvalidOperationException("Reference graph capture left an incomplete recursive node.");
        _finished = true;
        return _nodes.Select(static node => node!).ToArray();
    }

    private ulong CaptureDetached(IAcaciaReferenceObject reference)
    {
        if (_localIds.TryGetValue(reference, out int existing))
            return checked((ulong)existing);
        if (_nodes.Count == int.MaxValue)
            throw new InvalidOperationException("A detached reference graph exceeds the supported node count.");

        int localId = checked(_nodes.Count + 1);
        _localIds.Add(reference, localId);
        _nodes.Add(null);

        var writer = new AcaciaReferencePayloadWriter(this, localId);
        reference.CaptureAcaciaReferencePayload(writer);
        ScriptReferenceCapturedPayload payload = writer.Finish();
        if (!reference.AcaciaReferenceAttachment.IsDetached)
        {
            throw new InvalidOperationException(
                $"Reference graph node {localId} changed attachment state during payload capture.");
        }
        _nodes[localId - 1] = new ScriptReferenceCapturedNode(
            localId,
            reference,
            payload.ConcreteTypeId,
            payload.FixedBlob,
            payload.DynamicFields);
        return checked((ulong)localId);
    }

    private ulong EncodeAttached(ReferenceAttachment attachment)
    {
        if (attachment.EntityBits != _entityBits)
        {
            throw new InvalidOperationException(
                $"RID {attachment.ReferenceId} belongs to entity 0x{attachment.EntityBits:X16}, not destination entity 0x{_entityBits:X16}.");
        }
        if (attachment.TableOwnerId == 0 ||
            attachment.ReferenceId == 0 ||
            attachment.ReferenceId > ReferenceAttachment.MaxReferenceId ||
            attachment.TypeId == 0 ||
            attachment.LayoutId == 0)
        {
            throw new InvalidOperationException("An attached reference graph edge has an incomplete exact identity.");
        }
        if (_externalTableOwnerId == 0)
            _externalTableOwnerId = attachment.TableOwnerId;
        if (attachment.TableOwnerId != _externalTableOwnerId ||
            (_requiredTableOwnerId != 0 && attachment.TableOwnerId != _requiredTableOwnerId))
        {
            throw new InvalidOperationException(
                $"RID {attachment.ReferenceId} belongs to table owner {attachment.TableOwnerId}, not destination owner {_externalTableOwnerId}.");
        }
        return AttachedReferenceMarker | attachment.ReferenceId;
    }

    private void ThrowIfFinished()
    {
        if (_finished)
            throw new InvalidOperationException("A finished reference graph capture cannot be reused.");
    }

    private sealed class ReferenceObjectIdentityComparer : IEqualityComparer<IAcaciaReferenceObject>
    {
        internal static ReferenceObjectIdentityComparer Instance { get; } = new();

        public bool Equals(IAcaciaReferenceObject? left, IAcaciaReferenceObject? right) =>
            ReferenceEquals(left, right);

        public int GetHashCode(IAcaciaReferenceObject value) =>
            RuntimeHelpers.GetHashCode(value);
    }
}

internal sealed record ScriptReferenceCapturedNode(
    int LocalReferenceId,
    IAcaciaReferenceObject Reference,
    ulong ConcreteTypeId,
    byte[] FixedBlob,
    ScriptReferenceCapturedDynamicField[] DynamicFields);

internal sealed record ScriptReferenceCapturedGraph(
    ulong EncodedRoot,
    ulong ExternalTableOwnerId,
    ScriptReferenceCapturedNode[] Nodes);
