using Acacia.Engine;
using Acacia.Engine.Serialization;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public sealed class ForgedReferencePayload : IReferencePayload, IAcaciaReferenceObject
{
    public ulong AcaciaReferenceTypeId => 1;

    public ulong AcaciaReferenceLayoutId => 1;

    public ReferenceAttachment AcaciaReferenceAttachment => default;

    public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
    {
    }

    public void ClearAcaciaReferenceScratch()
    {
    }

    public void BindAcaciaReference(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId)
    {
    }

    public void InvalidateAcaciaReference(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId)
    {
    }
}
