#nullable enable
using System.Numerics;

namespace Acacia.Engine.Navigation;

/// <summary>
/// Bake-time statistics for a loaded navmesh, returned by
/// <see cref="NavMeshDebug3D.GetStats"/>. Used by the editor's Navigation
/// window to display vertex / polygon counts and a memory estimate.
/// </summary>
public readonly struct NavMeshStats3D
{
    /// <summary>Approximate in-memory size of the navmesh in bytes.</summary>
    public readonly ulong EstimatedBytes;

    /// <summary>Polygon-mesh vertex count.</summary>
    public readonly uint VertexCount;

    /// <summary>Polygon-mesh polygon count.</summary>
    public readonly uint PolygonCount;

    /// <summary>Off-mesh-link count baked into this navmesh.</summary>
    public readonly uint OffMeshLinkCount;

    /// <summary>Axis-aligned minimum corner of the navmesh's bounds.</summary>
    public readonly Vector3 BoundsMin;

    /// <summary>Axis-aligned maximum corner of the navmesh's bounds.</summary>
    public readonly Vector3 BoundsMax;

    internal NavMeshStats3D(
        ulong estimatedBytes,
        uint vertexCount,
        uint polygonCount,
        uint offMeshLinkCount,
        Vector3 boundsMin,
        Vector3 boundsMax)
    {
        EstimatedBytes = estimatedBytes;
        VertexCount = vertexCount;
        PolygonCount = polygonCount;
        OffMeshLinkCount = offMeshLinkCount;
        BoundsMin = boundsMin;
        BoundsMax = boundsMax;
    }
}

/// <summary>
/// Inspection of the loaded 3D navmeshes for the editor's Navigation window.
/// The overlay controls live on <see cref="NavDebugConfig"/>.
/// </summary>
public static class NavMeshDebug3D
{
    /// <summary>
    /// The agent type ids whose navmesh is currently loaded in the
    /// <c>NavigationWorld</c>. Returns an empty array when no navmesh is
    /// loaded.
    /// </summary>
    public static int[] LoadedAgentTypes
    {
        get
        {
            unsafe
            {
                uint capacity = 8;
                while (true)
                {
                    var buffer = new uint[capacity];
                    uint required;
                    fixed (uint* ptr = buffer)
                    {
                        ThrowIfFailed(
                            NativeMethods.acacia_nav3d_debug_loaded_agent_types(
                                (IntPtr)ptr,
                                capacity,
                                (IntPtr)(&required)),
                            "acacia_nav3d_debug_loaded_agent_types failed");
                    }
                    if (required > capacity)
                    {
                        capacity = required;
                        continue;
                    }
                    var result = new int[required];
                    for (int i = 0; i < result.Length; i++)
                    {
                        result[i] = (int)buffer[i];
                    }
                    return result;
                }
            }
        }
    }

    /// <summary>
    /// Read the navmesh statistics for the navmesh loaded for
    /// <paramref name="agentTypeId"/>. Returns <c>null</c> when no
    /// navmesh is loaded for that agent type.
    /// </summary>
    public static NavMeshStats3D? GetStats(int agentTypeId)
    {
        unsafe
        {
            FfiNavMeshStats3D stats = default;
            byte ok = NativeMethods.acacia_nav3d_debug_get_stats(
                (uint)agentTypeId,
                (IntPtr)(&stats));
            if (!NavigationGuards.ReadBoolByte(ok, nameof(GetStats)))
            {
                return null;
            }
            return new NavMeshStats3D(
                stats.EstimatedBytes,
                stats.VertexCount,
                stats.PolygonCount,
                stats.OffMeshLinkCount,
                new Vector3(stats.BoundsMin.X, stats.BoundsMin.Y, stats.BoundsMin.Z),
                new Vector3(stats.BoundsMax.X, stats.BoundsMax.Y, stats.BoundsMax.Z));
        }
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
