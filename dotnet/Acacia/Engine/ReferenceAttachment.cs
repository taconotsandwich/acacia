using System.ComponentModel;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

[EditorBrowsable(EditorBrowsableState.Never)]
public enum ReferenceAttachmentState : byte
{
    Detached = 0,
    Attached = 1,
    Collected = 2,
}

[EditorBrowsable(EditorBrowsableState.Never)]
public readonly struct ReferenceAttachment : IEquatable<ReferenceAttachment>
{
    public const ulong MaxReferenceId = long.MaxValue;

    public ReferenceAttachmentState State { get; }
    public ulong EntityBits { get; }
    public ulong TableOwnerId { get; }
    public ulong ReferenceId { get; }
    public ulong TypeId { get; }
    public ulong LayoutId { get; }

    public bool IsDetached => State == ReferenceAttachmentState.Detached;
    public bool IsAttached => State == ReferenceAttachmentState.Attached;
    public bool IsCollected => State == ReferenceAttachmentState.Collected;

    private ReferenceAttachment(
        ReferenceAttachmentState state,
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId)
    {
        State = state;
        EntityBits = entityBits;
        TableOwnerId = tableOwnerId;
        ReferenceId = referenceId;
        TypeId = typeId;
        LayoutId = layoutId;
    }

    public ReferenceAttachment Bind(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId)
    {
        if (!IsDetached)
        {
            throw new InvalidOperationException(
                $"A reference object can only be bound once; its current state is {State}.");
        }
        if (entityBits == 0)
            throw new ArgumentOutOfRangeException(nameof(entityBits), "An attached reference needs a non-zero entity.");
        if (tableOwnerId == 0)
            throw new ArgumentOutOfRangeException(nameof(tableOwnerId), "An attached reference needs a non-zero table owner ID.");
        if (referenceId == 0 || referenceId > MaxReferenceId)
        {
            throw new ArgumentOutOfRangeException(
                nameof(referenceId),
                $"An attached reference ID must be in the range 1..{MaxReferenceId}.");
        }
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId), "An attached reference needs a non-zero concrete type ID.");
        if (layoutId == 0)
            throw new ArgumentOutOfRangeException(nameof(layoutId), "An attached reference needs a non-zero layout ID.");

        return new ReferenceAttachment(
            ReferenceAttachmentState.Attached,
            entityBits,
            tableOwnerId,
            referenceId,
            typeId,
            layoutId);
    }

    public ReferenceAttachment Invalidate(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId)
    {
        if (!IsAttached)
        {
            throw new InvalidOperationException(
                $"Only an attached reference object can be invalidated; its current state is {State}.");
        }
        if (EntityBits != entityBits ||
            TableOwnerId != tableOwnerId ||
            ReferenceId != referenceId ||
            TypeId != typeId ||
            LayoutId != layoutId)
        {
            throw new InvalidOperationException(
                "Reference invalidation did not exactly match the object's attached identity.");
        }

        return new ReferenceAttachment(
            ReferenceAttachmentState.Collected,
            EntityBits,
            TableOwnerId,
            ReferenceId,
            TypeId,
            LayoutId);
    }

    public bool Equals(ReferenceAttachment other) =>
        State == other.State &&
        EntityBits == other.EntityBits &&
        TableOwnerId == other.TableOwnerId &&
        ReferenceId == other.ReferenceId &&
        TypeId == other.TypeId &&
        LayoutId == other.LayoutId;

    public override bool Equals(object? obj) =>
        obj is ReferenceAttachment other && Equals(other);

    public override int GetHashCode() =>
        HashCode.Combine(State, EntityBits, TableOwnerId, ReferenceId, TypeId, LayoutId);

    public static bool operator ==(ReferenceAttachment left, ReferenceAttachment right) =>
        left.Equals(right);

    public static bool operator !=(ReferenceAttachment left, ReferenceAttachment right) =>
        !left.Equals(right);
}

[EditorBrowsable(EditorBrowsableState.Never)]
public interface IAcaciaReferenceObject
{
    ulong AcaciaReferenceTypeId { get; }

    ulong AcaciaReferenceLayoutId { get; }

    ReferenceAttachment AcaciaReferenceAttachment { get; }

    void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer);

    void ClearAcaciaReferenceScratch();

    void BindAcaciaReference(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId);

    void InvalidateAcaciaReference(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId);
}
