using System.ComponentModel;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

[EditorBrowsable(EditorBrowsableState.Never)]
public readonly struct ReferenceAttachment : IEquatable<ReferenceAttachment>
{
    public const ulong MaxReferenceId = long.MaxValue;

    public ReferenceAttachmentState State { get; }
    public Entity Entity { get; }
    public ReferenceTableOwnerId TableOwnerId { get; }
    public ReferenceId ReferenceId { get; }
    public ReferenceTypeId TypeId { get; }
    public ReferenceLayoutId LayoutId { get; }

    public bool IsDetached => State == ReferenceAttachmentState.Detached;
    public bool IsAttached => State == ReferenceAttachmentState.Attached;
    public bool IsCollected => State == ReferenceAttachmentState.Collected;

    private ReferenceAttachment(
        ReferenceAttachmentState state,
        Entity entity,
        ReferenceTableOwnerId tableOwnerId,
        ReferenceId referenceId,
        ReferenceTypeId typeId,
        ReferenceLayoutId layoutId
    )
    {
        State = state;
        Entity = entity;
        TableOwnerId = tableOwnerId;
        ReferenceId = referenceId;
        TypeId = typeId;
        LayoutId = layoutId;
    }

    public ReferenceAttachment Bind(
        Entity entity,
        ReferenceTableOwnerId tableOwnerId,
        ReferenceId referenceId,
        ReferenceTypeId typeId,
        ReferenceLayoutId layoutId
    )
    {
        if (!IsDetached)
        {
            throw new InvalidOperationException(
                $"A reference object can only be bound once; its current state is {State}."
            );
        }
        if (entity.Bits == 0)
            throw new ArgumentOutOfRangeException(nameof(entity), "An attached reference needs a non-zero entity.");
        if (tableOwnerId.Value == 0)
            throw new ArgumentOutOfRangeException(
                nameof(tableOwnerId),
                "An attached reference needs a non-zero table owner ID."
            );
        if (referenceId.Value == 0 || referenceId.Value > MaxReferenceId)
        {
            throw new ArgumentOutOfRangeException(
                nameof(referenceId),
                $"An attached reference ID must be in the range 1..{MaxReferenceId}."
            );
        }
        if (typeId.Value == 0)
            throw new ArgumentOutOfRangeException(
                nameof(typeId),
                "An attached reference needs a non-zero concrete type ID."
            );
        if (layoutId.Value == 0)
            throw new ArgumentOutOfRangeException(
                nameof(layoutId),
                "An attached reference needs a non-zero layout ID."
            );

        return new ReferenceAttachment(
            ReferenceAttachmentState.Attached,
            entity,
            tableOwnerId,
            referenceId,
            typeId,
            layoutId
        );
    }

    public ReferenceAttachment Invalidate(
        Entity entity,
        ReferenceTableOwnerId tableOwnerId,
        ReferenceId referenceId,
        ReferenceTypeId typeId,
        ReferenceLayoutId layoutId
    )
    {
        if (!IsAttached)
        {
            throw new InvalidOperationException(
                $"Only an attached reference object can be invalidated; its current state is {State}."
            );
        }
        if (
            Entity != entity
            || TableOwnerId != tableOwnerId
            || ReferenceId != referenceId
            || TypeId != typeId
            || LayoutId != layoutId
        )
        {
            throw new InvalidOperationException(
                "Reference invalidation did not exactly match the object's attached identity."
            );
        }

        return new ReferenceAttachment(
            ReferenceAttachmentState.Collected,
            Entity,
            TableOwnerId,
            ReferenceId,
            TypeId,
            LayoutId
        );
    }

    public bool Equals(ReferenceAttachment other) =>
        State == other.State
        && Entity == other.Entity
        && TableOwnerId == other.TableOwnerId
        && ReferenceId == other.ReferenceId
        && TypeId == other.TypeId
        && LayoutId == other.LayoutId;

    public override bool Equals(object? obj) => obj is ReferenceAttachment other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(State, Entity, TableOwnerId, ReferenceId, TypeId, LayoutId);

    public static bool operator ==(ReferenceAttachment left, ReferenceAttachment right) => left.Equals(right);

    public static bool operator !=(ReferenceAttachment left, ReferenceAttachment right) => !left.Equals(right);
}
