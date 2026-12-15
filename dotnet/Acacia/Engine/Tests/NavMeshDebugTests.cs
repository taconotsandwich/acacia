using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation2D;
using Acacia.Engine.Navigation3D;

using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// C# binding-side tests for the navigation debug API. The runtime
/// behaviour (resource mutation, stats production) is covered by Rust
/// integration tests; these tests check that the managed wrappers
/// compile, marshal correctly, and respect documented defaults when the
/// native runtime is not loaded.
/// </summary>
public class NavMeshDebugTests
{
    [Fact]
    public void NavDebugFlags_IsFlagsEnum()
    {
        var combined = NavDebugFlags.WalkablePolygons | NavDebugFlags.AgentPaths;
        Assert.True(combined.HasFlag(NavDebugFlags.WalkablePolygons));
        Assert.True(combined.HasFlag(NavDebugFlags.AgentPaths));
        Assert.False(combined.HasFlag(NavDebugFlags.OffMeshLinks));
    }

    [Fact]
    public void NavDebugFlags_Bits_Match_Rust_Layout()
    {
        // Spot-check that the bit positions agree with the Rust bitfield.
        Assert.Equal(1u << 0, (uint)NavDebugFlags.WalkablePolygons);
        Assert.Equal(1u << 1, (uint)NavDebugFlags.PolygonEdges);
        Assert.Equal(1u << 3, (uint)NavDebugFlags.OffMeshLinks);
        Assert.Equal(1u << 4, (uint)NavDebugFlags.AgentPaths);
        Assert.Equal(1u << 10, (uint)NavDebugFlags.NavMeshWireframe);
    }

    [Fact]
    public void NavMeshStats3D_Constructor_Roundtrip()
    {
        var stats = new NavMeshStats3D(
            estimatedBytes: 1024,
            vertexCount: 10,
            polygonCount: 4,
            offMeshLinkCount: 1,
            boundsMin: new Vector3(-5, 0, -5),
            boundsMax: new Vector3(5, 1, 5));
        Assert.Equal(1024ul, stats.EstimatedBytes);
        Assert.Equal(10u, stats.VertexCount);
        Assert.Equal(4u, stats.PolygonCount);
        Assert.Equal(1u, stats.OffMeshLinkCount);
        Assert.Equal(new Vector3(-5, 0, -5), stats.BoundsMin);
        Assert.Equal(new Vector3(5, 1, 5), stats.BoundsMax);
    }

    [Fact]
    public void NavMeshStats2D_Constructor_Roundtrip()
    {
        var stats = new NavMeshStats2D(
            estimatedBytes: 512,
            vertexCount: 6,
            polygonCount: 2,
            boundsMin: new Vector2(-3, -4),
            boundsMax: new Vector2(3, 4));
        Assert.Equal(512ul, stats.EstimatedBytes);
        Assert.Equal(6u, stats.VertexCount);
        Assert.Equal(2u, stats.PolygonCount);
        Assert.Equal(new Vector2(-3, -4), stats.BoundsMin);
        Assert.Equal(new Vector2(3, 4), stats.BoundsMax);
    }

    [Fact]
    public void FfiNavMeshStats3D_Layout_Is_48_Bytes()
    {
        Assert.Equal(48, Marshal.SizeOf<FfiNavMeshStats3D>());
    }

    [Fact]
    public void FfiNavMeshStats3D_EstimatedBytes_Offset_Is_0()
    {
        Assert.Equal(0, Marshal.OffsetOf<FfiNavMeshStats3D>("EstimatedBytes").ToInt32());
    }

    [Fact]
    public void FfiNavMeshStats3D_VertexCount_Offset_Is_8()
    {
        Assert.Equal(8, Marshal.OffsetOf<FfiNavMeshStats3D>("VertexCount").ToInt32());
    }

    [Fact]
    public void FfiNavMeshStats2D_Layout_Is_32_Bytes()
    {
        Assert.Equal(32, Marshal.SizeOf<FfiNavMeshStats2D>());
        Assert.Equal(0, Marshal.OffsetOf<FfiNavMeshStats2D>("EstimatedBytes").ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiNavMeshStats2D>("VertexCount").ToInt32());
        Assert.Equal(12, Marshal.OffsetOf<FfiNavMeshStats2D>("PolygonCount").ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiNavMeshStats2D>("BoundsMin").ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiNavMeshStats2D>("BoundsMax").ToInt32());
    }

    [Fact]
    public void NavigationDebug_Surface_Exposes_Public_API()
    {
        // Reflect over the API surface to lock the public shape without
        // invoking any native calls.
        var config = typeof(NavDebugConfig);
        Assert.NotNull(config.GetProperty("Enabled"));
        Assert.NotNull(config.GetProperty("Flags"));
        Assert.NotNull(config.GetProperty("OverlayAlpha"));
        var world3d = typeof(NavigationWorld3D);
        Assert.Equal(typeof(uint[]), world3d.GetProperty("LoadedAgentTypes")!.PropertyType);
        Assert.NotNull(world3d.GetMethod("NavMeshStats", new[] { typeof(uint) }));
        var world2d = typeof(NavigationWorld2D);
        Assert.Equal(typeof(uint[]), world2d.GetProperty("LoadedAgentTypes")!.PropertyType);
        Assert.NotNull(world2d.GetMethod("NavMeshStats", new[] { typeof(uint) }));
    }

    // NOTE: tests that invoke the native runtime live in the Rust
    // `acacia-scripting-ffi::ffi::navigation_debug::tests` module. The
    // managed-side tests above lock the C# API shape; runtime behaviour
    // (resource mutation, stats production) is exercised by the Rust
    // crate.
}
