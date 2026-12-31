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
    public static unsafe int GetTerrainProbeResult(float* values, int capacity) =>
        CopyProbeValues(TerrainProbe.Values, TerrainProbe.Flags, values, capacity);

    /// <summary>
    /// Writes the exception the probe caught as UTF-8 into
    /// <paramref name="buffer"/>. Returns the byte length, or -1 when it does
    /// not fit.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_probe_error")]
    public static unsafe int GetTerrainProbeError(byte* buffer, int capacity) =>
        CopyProbeError(TerrainProbe.Error, buffer, capacity);

    [UnmanagedCallersOnly(EntryPoint = "create_terrain_settings_probe")]
    public static ulong CreateTerrainSettingsProbe()
    {
        EnsureGeneratedRuntime();
        TerrainSettingsProbe.Reset();
        return MarshalHelper.Alloc(new TerrainSettingsProbe());
    }

    /// <summary>The settings probe's counterpart of <see cref="GetTerrainProbeResult"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_settings_probe_result")]
    public static unsafe int GetTerrainSettingsProbeResult(float* values, int capacity) =>
        CopyProbeValues(TerrainSettingsProbe.Values, TerrainSettingsProbe.Flags, values, capacity);

    /// <summary>The settings probe's counterpart of <see cref="GetTerrainProbeError"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_settings_probe_error")]
    public static unsafe int GetTerrainSettingsProbeError(byte* buffer, int capacity) =>
        CopyProbeError(TerrainSettingsProbe.Error, buffer, capacity);

    [UnmanagedCallersOnly(EntryPoint = "create_terrain_physics_probe")]
    public static ulong CreateTerrainPhysicsProbe()
    {
        EnsureGeneratedRuntime();
        TerrainPhysicsProbe.Reset();
        return MarshalHelper.Alloc(new TerrainPhysicsProbe());
    }

    /// <summary>The physics probe's counterpart of <see cref="GetTerrainProbeResult"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_physics_probe_result")]
    public static unsafe int GetTerrainPhysicsProbeResult(float* values, int capacity) =>
        CopyProbeValues(TerrainPhysicsProbe.Values, TerrainPhysicsProbe.Flags, values, capacity);

    /// <summary>The physics probe's counterpart of <see cref="GetTerrainProbeError"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_physics_probe_error")]
    public static unsafe int GetTerrainPhysicsProbeError(byte* buffer, int capacity) =>
        CopyProbeError(TerrainPhysicsProbe.Error, buffer, capacity);

    [UnmanagedCallersOnly(EntryPoint = "create_terrain_streaming_source_probe")]
    public static ulong CreateTerrainStreamingSourceProbe()
    {
        EnsureGeneratedRuntime();
        TerrainStreamingSourceProbe.Reset();
        return MarshalHelper.Alloc(new TerrainStreamingSourceProbe());
    }

    /// <summary>The streaming-source probe's counterpart of <see cref="GetTerrainProbeResult"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_streaming_source_probe_result")]
    public static unsafe int GetTerrainStreamingSourceProbeResult(float* values, int capacity) =>
        CopyProbeValues(TerrainStreamingSourceProbe.Values, TerrainStreamingSourceProbe.Flags, values, capacity);

    /// <summary>The streaming-source probe's counterpart of <see cref="GetTerrainProbeError"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_streaming_source_probe_error")]
    public static unsafe int GetTerrainStreamingSourceProbeError(byte* buffer, int capacity) =>
        CopyProbeError(TerrainStreamingSourceProbe.Error, buffer, capacity);

    [UnmanagedCallersOnly(EntryPoint = "create_terrain_tile_rules_probe")]
    public static ulong CreateTerrainTileRulesProbe()
    {
        EnsureGeneratedRuntime();
        TerrainTileRulesProbe.Reset();
        return MarshalHelper.Alloc(new TerrainTileRulesProbe());
    }

    /// <summary>The tile-rules probe's counterpart of <see cref="GetTerrainProbeResult"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_tile_rules_probe_result")]
    public static unsafe int GetTerrainTileRulesProbeResult(float* values, int capacity) =>
        CopyProbeValues(TerrainTileRulesProbe.Values, TerrainTileRulesProbe.Flags, values, capacity);

    /// <summary>The tile-rules probe's counterpart of <see cref="GetTerrainProbeError"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_tile_rules_probe_error")]
    public static unsafe int GetTerrainTileRulesProbeError(byte* buffer, int capacity) =>
        CopyProbeError(TerrainTileRulesProbe.Error, buffer, capacity);

    [UnmanagedCallersOnly(EntryPoint = "create_terrain_holes_probe")]
    public static ulong CreateTerrainHolesProbe()
    {
        EnsureGeneratedRuntime();
        TerrainHolesProbe.Reset();
        return MarshalHelper.Alloc(new TerrainHolesProbe());
    }

    /// <summary>The holes probe's counterpart of <see cref="GetTerrainProbeResult"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_holes_probe_result")]
    public static unsafe int GetTerrainHolesProbeResult(float* values, int capacity) =>
        CopyProbeValues(TerrainHolesProbe.Values, TerrainHolesProbe.Flags, values, capacity);

    /// <summary>The holes probe's counterpart of <see cref="GetTerrainProbeError"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = "get_terrain_holes_probe_error")]
    public static unsafe int GetTerrainHolesProbeError(byte* buffer, int capacity) =>
        CopyProbeError(TerrainHolesProbe.Error, buffer, capacity);

    private static unsafe int CopyProbeValues(float[] recorded, int flags, float* values, int capacity)
    {
        if (values == null || capacity < recorded.Length)
            return -1;
        recorded.CopyTo(new Span<float>(values, capacity));
        return flags;
    }

    private static unsafe int CopyProbeError(string error, byte* buffer, int capacity)
    {
        var bytes = Encoding.UTF8.GetBytes(error);
        if (buffer == null || bytes.Length > capacity)
            return -1;
        bytes.CopyTo(new Span<byte>(buffer, capacity));
        return bytes.Length;
    }
}
