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
    byte Bit,
    bool RequiresExclusiveRuntime = false);

internal sealed record LifecycleDescriptor(
    TypeDefinition Script,
    MethodDefinition Callback,
    ulong TypeId,
    byte CallbackBit,
    LifecycleAccessMode AccessMode,
    IReadOnlyList<ulong> ManagedStateTypeIds);

internal static class LifecycleDescriptorModel
{
    internal const ulong ManagedScriptStateDomain = 0x4143414349414D53UL;

    internal static IReadOnlyList<LifecycleCallback> Callbacks { get; } =
        new LifecycleCallback[]
        {
            new("Acacia.Engine.IAwake", "Awake", 1 << 0),
            new("Acacia.Engine.IStart", "Start", 1 << 1),
            new("Acacia.Engine.IUpdate", "Update", 1 << 2),
            new("Acacia.Engine.IFixedUpdate", "FixedUpdate", 1 << 3),
            new("Acacia.Engine.ILateUpdate", "LateUpdate", 1 << 4),
            new("Acacia.Engine.IOnEnable", "OnEnable", 1 << 5),
            new("Acacia.Engine.IOnDisable", "OnDisable", 1 << 6, true),
            new("Acacia.Engine.IOnDestroy", "OnDestroy", 1 << 7, true),
        };
}
