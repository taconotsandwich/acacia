using System.Collections.Generic;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

internal enum LifecycleAccessMode : byte
{
    WorldExclusive = 0,
    Declared = 1,
}

internal readonly record struct LifecycleCallback(
    string InterfaceFullName,
    string MethodName,
    ushort Bit,
    bool RequiresExclusiveRuntime = false);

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

    internal static IReadOnlyList<LifecycleCallback> Callbacks { get; } =
        new LifecycleCallback[]
        {
            new(ManagedTypeNames.IAwake, "Awake", 1 << 0),
            new(ManagedTypeNames.IStart, "Start", 1 << 1),
            new(ManagedTypeNames.IUpdate, "Update", 1 << 2),
            new(ManagedTypeNames.IFixedUpdate, "FixedUpdate", 1 << 3),
            new(ManagedTypeNames.ILateUpdate, "LateUpdate", 1 << 4),
            new(ManagedTypeNames.IOnEnable, "OnEnable", 1 << 5),
            new(ManagedTypeNames.IOnDisable, "OnDisable", 1 << 6, true),
            new(ManagedTypeNames.IOnDestroy, "OnDestroy", 1 << 7, true),
            new(ManagedTypeNames.IOnApplicationQuit, "OnApplicationQuit", 1 << 8, true),
            new(
                ManagedTypeNames.IOnApplicationFocusGained,
                "OnApplicationFocusGained",
                1 << 9,
                true),
            new(
                ManagedTypeNames.IOnApplicationFocusLost,
                "OnApplicationFocusLost",
                1 << 10,
                true),
        };
}
