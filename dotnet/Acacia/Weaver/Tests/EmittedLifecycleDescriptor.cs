namespace Acacia.Weaver.Tests;

internal readonly record struct EmittedLifecycleDescriptor(
    ulong TypeId,
    ushort CallbackBit,
    byte AccessMode,
    IReadOnlyList<ulong> ManagedStateTypeIds
)
{
    internal bool HasManagedStateDomain => ManagedStateTypeIds.Count != 0;
}
