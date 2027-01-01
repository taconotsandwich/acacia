using System.ComponentModel;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

[EditorBrowsable(EditorBrowsableState.Never)]
public interface IAcaciaReferenceObject
{
    ReferenceTypeId AcaciaReferenceTypeId { get; }

    ReferenceLayoutId AcaciaReferenceLayoutId { get; }

    ReferenceAttachment AcaciaReferenceAttachment { get; }

    void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer);

    void ClearAcaciaReferenceScratch();

    void BindAcaciaReference(
        Entity entity,
        ReferenceTableOwnerId tableOwnerId,
        ReferenceId referenceId,
        ReferenceTypeId typeId,
        ReferenceLayoutId layoutId
    );

    void InvalidateAcaciaReference(
        Entity entity,
        ReferenceTableOwnerId tableOwnerId,
        ReferenceId referenceId,
        ReferenceTypeId typeId,
        ReferenceLayoutId layoutId
    );
}
