using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

internal readonly record struct ScriptOwnerKey(
    ScriptOwnerKind Kind,
    ulong EntityBits,
    ulong TypeId,
    ulong LayoutId,
    ulong TableOwnerId,
    ulong ReferenceId
) : IComparable<ScriptOwnerKey>
{
    internal static ScriptOwnerKey ForScript(
        ulong entityBits,
        ulong scriptTypeId,
        ulong layoutId,
        ulong attachmentIdentity
    )
    {
        if (entityBits == 0)
            throw new ArgumentOutOfRangeException(nameof(entityBits));
        if (scriptTypeId == 0)
            throw new ArgumentOutOfRangeException(nameof(scriptTypeId));
        if (layoutId == 0)
            throw new ArgumentOutOfRangeException(nameof(layoutId));
        if (attachmentIdentity == 0)
            throw new ArgumentOutOfRangeException(nameof(attachmentIdentity));
        return new ScriptOwnerKey(ScriptOwnerKind.Script, entityBits, scriptTypeId, layoutId, attachmentIdentity, 0);
    }

    internal static ScriptOwnerKey ForReference(ReferenceAttachment attachment)
    {
        if (!attachment.IsAttached)
            throw new InvalidOperationException("A packet owner requires an attached reference object.");
        return new ScriptOwnerKey(
            ScriptOwnerKind.Reference,
            attachment.Entity.Bits,
            attachment.TypeId.Value,
            attachment.LayoutId.Value,
            attachment.TableOwnerId.Value,
            attachment.ReferenceId.Value
        );
    }

    internal void Validate()
    {
        if (EntityBits == 0 || TypeId == 0 || LayoutId == 0)
            throw new InvalidDataException("Script packet owner identity contains a reserved zero value.");
        if (Kind == ScriptOwnerKind.Script)
        {
            if (TableOwnerId == 0 || ReferenceId != 0)
                throw new InvalidDataException("Script packet script-owner identity is not canonical.");
            return;
        }
        if (
            Kind != ScriptOwnerKind.Reference
            || TableOwnerId == 0
            || ReferenceId == 0
            || ReferenceId > ReferenceAttachment.MaxReferenceId
        )
        {
            throw new InvalidDataException("Script packet reference-owner identity is not canonical.");
        }
    }

    public int CompareTo(ScriptOwnerKey other)
    {
        int comparison = Kind.CompareTo(other.Kind);
        if (comparison != 0)
            return comparison;
        comparison = EntityBits.CompareTo(other.EntityBits);
        if (comparison != 0)
            return comparison;
        comparison = TypeId.CompareTo(other.TypeId);
        if (comparison != 0)
            return comparison;
        comparison = LayoutId.CompareTo(other.LayoutId);
        if (comparison != 0)
            return comparison;
        comparison = TableOwnerId.CompareTo(other.TableOwnerId);
        return comparison != 0 ? comparison : ReferenceId.CompareTo(other.ReferenceId);
    }
}
