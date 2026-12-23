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
        WorldPoseProbeScript.ObservedLate = null;
        return MarshalHelper.Alloc(new WorldPoseProbeScript());
    }

    /// <summary>
    /// Writes the x, y and z of each world position the probe read to
    /// <paramref name="values"/>, up to <paramref name="capacity"/> floats. Returns
    /// how many floats it read, 0 when its callback did not finish.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "read_world_pose_probe")]
    public static unsafe int ReadWorldPoseProbe(float* values, int capacity) =>
        CopyPositions(WorldPoseProbeScript.Observed, new Span<float>(values, capacity));

    /// <summary><see cref="ReadWorldPoseProbe"/> for the world positions the probe's late update read.</summary>
    [UnmanagedCallersOnly(EntryPoint = "read_late_world_pose_probe")]
    public static unsafe int ReadLateWorldPoseProbe(float* values, int capacity) =>
        CopyPositions(WorldPoseProbeScript.ObservedLate, new Span<float>(values, capacity));

    private static int CopyPositions(Vector3[]? positions, Span<float> values)
    {
        var observed = MemoryMarshal.Cast<Vector3, float>(positions.AsSpan());
        observed[..Math.Min(observed.Length, values.Length)].CopyTo(values);
        return observed.Length;
    }
}
