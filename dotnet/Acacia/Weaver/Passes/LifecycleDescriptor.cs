using Mono.Cecil;

namespace Acacia.Weaver.Passes;

internal sealed record LifecycleDescriptor(
    TypeDefinition Script,
    MethodDefinition Callback,
    ulong TypeId,
    ushort CallbackBit,
    LifecycleAccessMode AccessMode,
    IReadOnlyList<ulong> ManagedStateTypeIds
);
