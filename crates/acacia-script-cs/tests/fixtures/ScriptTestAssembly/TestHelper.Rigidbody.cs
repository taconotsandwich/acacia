using System.Runtime.InteropServices;
using Acacia.Engine;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    [UnmanagedCallersOnly(EntryPoint = "create_rigidbody_probe")]
    public static ulong CreateRigidbodyProbe()
    {
        EnsureGeneratedRuntime();
        RigidbodyProbe.Reset();
        return MarshalHelper.Alloc(new RigidbodyProbe());
    }

    /// <summary>The rigidbody probe's counterpart of <see cref="GetTerrainProbeResult"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_rigidbody_probe_result")]
    public static unsafe int GetRigidbodyProbeResult(float* values, int capacity) =>
        CopyProbeValues(RigidbodyProbe.Values, RigidbodyProbe.Flags, values, capacity);

    /// <summary>The rigidbody probe's counterpart of <see cref="GetTerrainProbeError"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_rigidbody_probe_error")]
    public static unsafe int GetRigidbodyProbeError(byte* buffer, int capacity) =>
        CopyProbeError(RigidbodyProbe.Error, buffer, capacity);
}
