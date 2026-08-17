#nullable enable
using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Navigation;

/// <summary>
/// Bitfield selecting which navigation debug visualization layers are drawn
/// by the editor's nav overlay. Mirrors the Rust
/// <c>acacia_navigation_core::NavDebugFlags</c> bitfield. Combine values with
/// <c>|</c>.
/// </summary>
[Flags]
public enum NavDebugFlags : uint
{
    None = 0,
    WalkablePolygons = 1 << 0,
    PolygonEdges = 1 << 1,
    AreaColors = 1 << 2,
    OffMeshLinks = 1 << 3,
    AgentPaths = 1 << 4,
    AgentVelocities = 1 << 5,
    AgentRadii = 1 << 6,
    ObstacleCarve = 1 << 7,
    PreferredVsActual = 1 << 8,
    NextWaypoint = 1 << 9,
    NavmeshWireframe = 1 << 10,
    All = uint.MaxValue,
}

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
/// Engine-side debug controls for the navigation overlay. Mirrors
/// <c>Acacia.Engine.Physics3D.DebugDraw</c>. The editor framework is still
/// in flux -- this class lets the future editor wire the overlay through
/// the same FFI surface that gameplay code uses.
/// </summary>
public static class NavMeshDebug3D
{
    private static bool _enabled;
    private static NavDebugFlags _flags = NavDebugFlags.WalkablePolygons | NavDebugFlags.PolygonEdges;
    private static float _overlayAlpha = 0.5f;

    /// <summary>
    /// Enable or disable the navigation debug overlay. While disabled the
    /// <c>nav_debug_draw</c> system empties its buffer and produces no
    /// primitives.
    /// </summary>
    public static bool Enabled
    {
        get => _enabled;
        set
        {
            ThrowIfFailed(
                NativeMethods.acacia_nav_debug_set_enabled(value ? (byte)1 : (byte)0),
                "Navigation debug enabled change failed");
            _enabled = value;
        }
    }

    /// <summary>
    /// Which debug layers are drawn. Combine values with the bitwise OR
    /// operator. Default is
    /// <see cref="NavDebugFlags.WalkablePolygons"/> | <see cref="NavDebugFlags.PolygonEdges"/>.
    /// </summary>
    public static NavDebugFlags Flags
    {
        get
        {
            unsafe
            {
                uint bits;
                ThrowIfFailed(
                    NativeMethods.acacia_nav_debug_get_flags((IntPtr)(&bits)),
                    "Navigation debug flags read failed");
                _flags = (NavDebugFlags)bits;
            }
            return _flags;
        }
        set
        {
            ThrowIfFailed(
                NativeMethods.acacia_nav_debug_set_flags((uint)value),
                "Navigation debug flags change failed");
            _flags = value;
        }
    }

    /// <summary>
    /// Alpha multiplier applied to the polygon fill in the navigation
    /// overlay. Clamped to <c>0..1</c> at the FFI boundary.
    /// </summary>
    public static float OverlayAlpha
    {
        get
        {
            unsafe
            {
                float native;
                ThrowIfFailed(
                    NativeMethods.acacia_nav_debug_get_overlay_alpha((IntPtr)(&native)),
                    "Navigation debug overlay alpha read failed");
                NavigationGuards.RequireFinite(native, nameof(OverlayAlpha));
                if (native is < 0f or > 1f)
                    throw new InvalidOperationException("Navigation debug overlay alpha must be between 0 and 1.");
                _overlayAlpha = native;
            }
            return _overlayAlpha;
        }
        set
        {
            NavigationGuards.RequireFinite(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_nav_debug_set_overlay_alpha(value),
                "Navigation debug overlay alpha change failed");
            _overlayAlpha = Math.Clamp(value, 0f, 1f);
        }
    }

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
                while (capacity > 0)
                {
                    var buffer = new uint[capacity];
                    int written;
                    fixed (uint* ptr = buffer)
                    {
                        written = NativeMethods.acacia_nav_debug_loaded_agent_types(
                            (IntPtr)ptr,
                            capacity);
                    }
                    if (written < 0)
                    {
                        if (written is NavigationErrorCodes.InvalidArg or NavigationErrorCodes.NoWorld)
                            throw new InvalidOperationException(
                                NativeErrors.Describe($"acacia_nav_debug_loaded_agent_types failed (rc={written})"));

                        // Negated total -- grow and retry.
                        uint required = (uint)(-written);
                        if (required <= capacity)
                        {
                            throw new InvalidOperationException(
                                NativeErrors.Describe($"acacia_nav_debug_loaded_agent_types failed (rc={written})"));
                        }
                        capacity = required;
                        continue;
                    }
                    if (written == 0)
                    {
                        return Array.Empty<int>();
                    }
                    var result = new int[written];
                    for (int i = 0; i < written; i++)
                    {
                        result[i] = (int)buffer[i];
                    }
                    return result;
                }
                return Array.Empty<int>();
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
            FfiNavMeshStats stats = default;
            byte ok = NativeMethods.acacia_nav_debug_get_stats(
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
