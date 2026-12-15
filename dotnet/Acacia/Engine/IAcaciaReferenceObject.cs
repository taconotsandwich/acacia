using System.ComponentModel;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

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
