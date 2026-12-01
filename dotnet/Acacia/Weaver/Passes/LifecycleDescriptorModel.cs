using Mono.Cecil;

namespace Acacia.Weaver.Passes;

internal enum LifecycleAccessMode : byte
{
    WorldExclusive = 0,
    Declared = 1,
}

internal sealed record LifecycleDescriptor(
    TypeDefinition Script,
    MethodDefinition Callback,
    ulong TypeId,
    ushort CallbackBit,
    LifecycleAccessMode AccessMode,
    IReadOnlyList<ulong> ManagedStateTypeIds);

internal static class LifecycleDescriptorModel
{
    internal const ulong ManagedScriptStateDomain = 0x4143414349414D53UL;
}
