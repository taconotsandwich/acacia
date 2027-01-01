using Acacia.Engine;
using Acacia.Engine.CompilerServices;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public sealed class ForgedReferencePayload : IReferencePayload, IAcaciaReferenceObject
{
    public ReferenceTypeId AcaciaReferenceTypeId => new(1);

    public ReferenceLayoutId AcaciaReferenceLayoutId => new(1);

    public ReferenceAttachment AcaciaReferenceAttachment => default;

    public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) { }

    public void ClearAcaciaReferenceScratch() { }

    public void BindAcaciaReference(
        Entity entity,
        ReferenceTableOwnerId tableOwnerId,
        ReferenceId referenceId,
        ReferenceTypeId typeId,
        ReferenceLayoutId layoutId
    ) { }

    public void InvalidateAcaciaReference(
        Entity entity,
        ReferenceTableOwnerId tableOwnerId,
        ReferenceId referenceId,
        ReferenceTypeId typeId,
        ReferenceLayoutId layoutId
    ) { }
}
