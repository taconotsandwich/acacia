namespace Acacia.Engine;

internal readonly record struct ScriptResolvedReferenceKey(
    uint FieldId,
    ScriptResolvedReferenceRole Role,
    uint WireOffset
);
