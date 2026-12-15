
namespace Acacia.Engine;

internal readonly record struct ScriptPatchResultRecord(
    uint FieldId,
    ulong NewFieldRevision);
