using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    [UnmanagedCallersOnly(EntryPoint = "create_terrain_probe")]
    public static ulong CreateTerrainProbe()
    {
        EnsureGeneratedRuntime();
        TerrainProbe.Reset();
        return MarshalHelper.Alloc(new TerrainProbe());
    }

    /// <summary>
    /// Copies the probe's recorded values into <paramref name="values"/> and
    /// returns its flags, or -1 when <paramref name="capacity"/> is too small.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_probe_result")]
    public static unsafe int GetTerrainProbeResult(float* values, int capacity)
    {
        if (values == null || capacity < TerrainProbe.Values.Length)
            return -1;
        TerrainProbe.Values.CopyTo(new Span<float>(values, capacity));
        return TerrainProbe.Flags;
    }

    /// <summary>
    /// Writes the exception the probe caught as UTF-8 into
    /// <paramref name="buffer"/>. Returns the byte length, or -1 when it does
    /// not fit.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_probe_error")]
    public static unsafe int GetTerrainProbeError(byte* buffer, int capacity)
    {
        var bytes = Encoding.UTF8.GetBytes(TerrainProbe.Error);
        if (buffer == null || bytes.Length > capacity)
            return -1;
        bytes.CopyTo(new Span<byte>(buffer, capacity));
        return bytes.Length;
    }
}
