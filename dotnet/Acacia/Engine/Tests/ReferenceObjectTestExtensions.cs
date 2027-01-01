using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Tests;

internal static class ReferenceObjectTestExtensions
{
    internal static ReferenceAttachment Attached(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId
    ) =>
        default(ReferenceAttachment).Bind(
            new Entity(entityBits),
            new ReferenceTableOwnerId(tableOwnerId),
            new ReferenceId(referenceId),
            new ReferenceTypeId(typeId),
            new ReferenceLayoutId(layoutId)
        );

    internal static void Bind(
        this IAcaciaReferenceObject reference,
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId
    ) =>
        reference.BindAcaciaReference(
            new Entity(entityBits),
            new ReferenceTableOwnerId(tableOwnerId),
            new ReferenceId(referenceId),
            new ReferenceTypeId(typeId),
            new ReferenceLayoutId(layoutId)
        );

    internal static void Invalidate(
        this IAcaciaReferenceObject reference,
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId
    ) =>
        reference.InvalidateAcaciaReference(
            new Entity(entityBits),
            new ReferenceTableOwnerId(tableOwnerId),
            new ReferenceId(referenceId),
            new ReferenceTypeId(typeId),
            new ReferenceLayoutId(layoutId)
        );
}
