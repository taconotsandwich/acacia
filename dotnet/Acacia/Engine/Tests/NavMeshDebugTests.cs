using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Navigation;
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
        Assert.Equal(1u << 10, (uint)NavDebugFlags.NavmeshWireframe);
    }

    [Fact]
    public void NavMeshStats_Constructor_Roundtrip()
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
    public void NavigationDebug_Surface_Exposes_Public_API()
    {
        // Reflect over the API surface to lock the public shape without
        // invoking any native calls.
        var config = typeof(NavDebugConfig);
        Assert.NotNull(config.GetProperty("Enabled"));
        Assert.NotNull(config.GetProperty("Flags"));
        Assert.NotNull(config.GetProperty("OverlayAlpha"));
        var world = typeof(NavigationWorld3D);
        Assert.NotNull(world.GetProperty("LoadedAgentTypes"));
        Assert.NotNull(world.GetMethod("NavmeshStats", new[] { typeof(int) }));
    }

    // NOTE: tests that invoke the native runtime live in the Rust
    // `acacia-scripting-ffi::ffi::navigation_debug::tests` module. The
    // managed-side tests above lock the C# API shape; runtime behaviour
    // (resource mutation, stats production) is exercised by the Rust
    // crate.
}
