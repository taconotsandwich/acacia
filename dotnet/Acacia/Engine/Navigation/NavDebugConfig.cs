#nullable enable

namespace Acacia.Engine.Navigation;

/// <summary>
/// Bitfield selecting which navigation debug visualization layers are drawn
/// by the editor's nav overlay. Mirrors the Rust
/// <c>acacia_navigation::debug::NavDebugFlags</c> bitfield. Combine values with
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
/// Engine-side debug controls for the navigation overlay, shared by the 2D
/// and 3D navigation runtimes. Mirrors the Rust <c>NavDebugConfig</c>
/// resource.
/// </summary>
public static class NavDebugConfig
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

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
