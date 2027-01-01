namespace Acacia.Weaver.Tests;

internal readonly record struct EmittedLifecycleDescriptor(
    ulong TypeId,
    uint CallbackBit,
    byte AccessMode,
    IReadOnlyList<ulong> ManagedStateTypeIds
)
{
    internal bool HasManagedStateDomain => ManagedStateTypeIds.Count != 0;
}
