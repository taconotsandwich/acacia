using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal sealed record ScriptReferenceCapturedNode(
    int LocalReferenceId,
    IAcaciaReferenceObject Reference,
    ulong ConcreteTypeId,
    byte[] FixedBlob,
    ScriptReferenceCapturedDynamicField[] DynamicFields
);
