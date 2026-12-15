namespace Acacia.Engine.Tests;

internal sealed partial class FixedBlobReferenceScript : AcaciaScript
{
    internal static ulong LayoutId { get; set; }

    protected override ulong WovenScriptLayoutId => LayoutId;

    internal ulong ReadBlobField(uint fieldId)
        => ReadFixedField<ulong>(fieldId, 0, sizeof(ulong));

    internal object? ReadReference(uint fieldId)
        => ReadSerializedReferenceField<object>(fieldId, 0, "Target");

    internal void ClearReference(uint fieldId)
        => OwnerCache.WriteFixed(fieldId, 0, sizeof(ulong), 0UL);
}
