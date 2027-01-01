using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Tests;

public sealed partial class ScriptImplicitWriteBatchTests
{
    private sealed class ResolutionTestReference : IAcaciaReferenceObject
    {
        private ReferenceAttachment _attachment;

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;

        public ReferenceTypeId AcaciaReferenceTypeId => new(0x600);

        public ReferenceLayoutId AcaciaReferenceLayoutId => new(0x700);

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) =>
            throw new NotSupportedException();

        public void ClearAcaciaReferenceScratch() { }

        public void BindAcaciaReference(
            Entity entity,
            ReferenceTableOwnerId tableOwnerId,
            ReferenceId referenceId,
            ReferenceTypeId typeId,
            ReferenceLayoutId layoutId
        ) => _attachment = _attachment.Bind(entity, tableOwnerId, referenceId, typeId, layoutId);

        public void InvalidateAcaciaReference(
            Entity entity,
            ReferenceTableOwnerId tableOwnerId,
            ReferenceId referenceId,
            ReferenceTypeId typeId,
            ReferenceLayoutId layoutId
        ) => _attachment = _attachment.Invalidate(entity, tableOwnerId, referenceId, typeId, layoutId);
    }
}
