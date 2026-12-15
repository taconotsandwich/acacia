namespace Acacia.Engine;

internal sealed record ScriptResolvedReferenceValue(
    ScriptResolvedReferenceRecord Record,
    string? CanonicalTypeName);
