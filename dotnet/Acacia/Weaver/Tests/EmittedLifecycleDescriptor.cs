using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Shared;
using Acacia.Weaver.Passes;
using Mono.Cecil;
using Mono.Cecil.Cil;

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
