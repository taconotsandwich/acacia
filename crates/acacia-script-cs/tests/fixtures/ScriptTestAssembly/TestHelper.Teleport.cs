using System.Runtime.InteropServices;
using Acacia.Engine;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    [UnmanagedCallersOnly(EntryPoint = "create_teleport_probe")]
    public static ulong CreateTeleportProbe()
    {
        EnsureGeneratedRuntime();
        TeleportProbeScript.Calls = 0;
        TeleportProbeScript.Rejected = false;
        TeleportProbeScript.ObservedLocalX = 0f;
        return MarshalHelper.Alloc(new TeleportProbeScript());
    }

    [UnmanagedCallersOnly(EntryPoint = "read_teleport_probe")]
    public static ulong ReadTeleportProbe()
    {
        return (uint)TeleportProbeScript.ObservedLocalX
            | ((ulong)(TeleportProbeScript.Rejected ? 1u : 0u) << 32)
            | ((ulong)TeleportProbeScript.Calls << 40);
    }
}
