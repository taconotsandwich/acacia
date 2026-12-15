namespace Acacia.Engine.Serialization;

internal sealed record ScriptReferenceCapturedDynamicField(
    uint FieldId,
    string FieldName,
    byte[] Data);
