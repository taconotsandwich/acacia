namespace Acacia.Engine.Serialization;

internal readonly record struct ScriptReferenceCapturedPayload(
    ulong ConcreteTypeId,
    byte[] FixedBlob,
    ScriptReferenceCapturedDynamicField[] DynamicFields
);
