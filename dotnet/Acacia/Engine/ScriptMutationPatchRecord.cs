
namespace Acacia.Engine;

internal readonly record struct ScriptMutationPatchRecord(
    uint FieldId,
    ScriptMutationPatchFlags Flags,
    ulong ExpectedFieldRevision,
    uint ValueOffset,
    uint ValueLength);
