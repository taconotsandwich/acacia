using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    /// <summary>Makes the script that reads and places world poses in one callback.</summary>
    [UnmanagedCallersOnly(EntryPoint = "create_world_pose_probe")]
    public static ulong CreateWorldPoseProbe()
    {
        EnsureGeneratedRuntime();
        WorldPoseProbeScript.Observed = null;
        return MarshalHelper.Alloc(new WorldPoseProbeScript());
    }

    /// <summary>
    /// Writes the x, y and z of each world position the probe read to
    /// <paramref name="values"/>, up to <paramref name="capacity"/> floats. Returns
    /// how many floats it read, 0 when its callback did not finish.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "read_world_pose_probe")]
    public static unsafe int ReadWorldPoseProbe(float* values, int capacity)
    {
        var observed = MemoryMarshal.Cast<Vector3, float>(WorldPoseProbeScript.Observed.AsSpan());
        observed[..Math.Min(observed.Length, capacity)].CopyTo(new Span<float>(values, capacity));
        return observed.Length;
    }
}
