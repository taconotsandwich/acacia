using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation3D;

using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests for <see cref="TiledNavMesh"/>, <see cref="TiledNavMeshQuery"/>,
/// <see cref="NavMeshTile"/>, and <see cref="TileSource"/>.
/// </summary>
public class TiledNavMeshTests
{
    [Fact]
    public void Constructor_WithZeroTileSize_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new TiledNavMesh(0f, 0u));
    }

    [Fact]
    public void Constructor_WithNegativeTileSize_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new TiledNavMesh(-1f, 0u));
    }

    [Fact]
    public void Constructor_WithNaNTileSize_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new TiledNavMesh(float.NaN, 0u));
    }

    [Fact]
    public void Constructor_WithInfiniteTileSize_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new TiledNavMesh(float.PositiveInfinity, 0u));
    }

    [Fact]
    public void TiledNavMesh_Exposes_Public_API()
    {
        var t = typeof(TiledNavMesh);
        Assert.NotNull(t.GetConstructor(new[] { typeof(float), typeof(uint) }));
        Assert.NotNull(t.GetProperty("TileSize"));
        Assert.NotNull(t.GetProperty("AgentTypeId"));
        Assert.NotNull(t.GetProperty("Generation"));
        Assert.NotNull(t.GetProperty("LoadedTiles"));
        Assert.NotNull(t.GetProperty("LoadedTileCount"));
        Assert.NotNull(t.GetMethod("IsLoaded", new[] { typeof(TileCoord) }));
        Assert.NotNull(t.GetMethod("Tile", new[] { typeof(TileCoord) }));
        Assert.NotNull(t.GetMethod("QueryTilesInAabb", new[] { typeof(Vector3), typeof(Vector3) }));
        Assert.NotNull(t.GetMethod("LoadTile", new[] { typeof(NavMeshTile) }));
        Assert.NotNull(t.GetMethod("LoadTile", new[] { typeof(TileCoord), typeof(NavMeshTile) }));
        Assert.NotNull(t.GetMethod("UnloadTile", new[] { typeof(TileCoord) }));
        Assert.Null(t.GetMethod("UnloadTile", new[] { typeof(int), typeof(int) }));
        Assert.NotNull(t.GetMethod("SetStreamingSource", new[] { typeof(TileSource) }));
        Assert.Null(t.GetMethod("LoadTileFromBytes"));
        Assert.Null(t.GetMethod("SetFilesystemSource"));
        Assert.Null(t.GetMethod("FindPath"));
        Assert.Null(t.GetMethod("TryFindPath"));
        Assert.NotNull(t.GetMethod("Dispose"));
        Assert.Contains(typeof(IDisposable), t.GetInterfaces());

        var q = typeof(TiledNavMeshQuery);
        Assert.NotNull(q.GetConstructor(new[] { typeof(TiledNavMesh) }));
        Assert.NotNull(q.GetProperty("Tiled"));
        Assert.NotNull(q.GetMethod("SetAreaCost", new[] { typeof(byte), typeof(float) }));
        Assert.NotNull(q.GetMethod("AreaCost", new[] { typeof(byte) }));
        Assert.NotNull(q.GetMethod("FindNearestPoly", new[] { typeof(Vector3), typeof(Vector3) }));
        Assert.NotNull(q.GetMethod("FindPath", new[] { typeof(Vector3), typeof(Vector3) }));
        Assert.NotNull(q.GetMethod(
            "TryFindPath",
            new[] { typeof(Vector3), typeof(Vector3), typeof(NavPath3D).MakeByRefType() }));
        Assert.Contains(typeof(IDisposable), q.GetInterfaces());

        var tile = typeof(NavMeshTile);
        Assert.NotNull(tile.GetMethod("FromBytes", new[] { typeof(ReadOnlySpan<byte>) }));
        Assert.NotNull(tile.GetProperty("Coord"));
        Assert.NotNull(tile.GetProperty("PolygonCount"));
        Assert.Contains(typeof(IDisposable), tile.GetInterfaces());

        var source = typeof(TileSource);
        Assert.True(source.IsAbstract);
        Assert.Null(source.GetMethod("Filesystem"));
        var fsSource = typeof(FilesystemTileSource);
        Assert.True(typeof(TileSource).IsAssignableFrom(fsSource));
        Assert.NotNull(fsSource.GetConstructor(new[] { typeof(string), typeof(string) }));
    }

    [Fact]
    public void TiledNavMesh_Is_Sealed_And_Public()
    {
        var t = typeof(TiledNavMesh);
        Assert.True(t.IsSealed);
        Assert.True(t.IsPublic);
    }

    [Fact]
    public void Constructor_WithValidArgs_CreatesHandle()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(64f, 0u);
        Assert.NotNull(mesh);
    }

    [Fact]
    public void Dispose_Twice_IsIdempotent()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        var mesh = new TiledNavMesh(32f, 0u);
        mesh.Dispose();
        var ex = Record.Exception(() => mesh.Dispose());
        Assert.Null(ex);
    }

    [Fact]
    public void NavMeshTile_FromBytes_WithEmptyBytes_Throws()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        Assert.Throws<ArgumentException>(() => NavMeshTile.FromBytes(ReadOnlySpan<byte>.Empty));
    }

    [Fact]
    public void NavMeshTile_FromBytes_WithInvalidBytes_Throws()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        byte[] garbage = { 0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x11, 0x22, 0x33 };
        Assert.Throws<ArgumentException>(() => NavMeshTile.FromBytes(garbage));
    }

    [Fact]
    public void UnloadTile_NonExistent_ReturnsFalse()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        Assert.False(mesh.UnloadTile(new TileCoord(123, 456)));
    }

    [Fact]
    public void TryFindPath_OnEmptyMesh_ReturnsFalseAndEmpty()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        var query = new TiledNavMeshQuery(mesh);
        bool ok = query.TryFindPath(Vector3.Zero, new Vector3(5f, 0f, 5f), out NavPath3D path);
        Assert.False(ok);
        Assert.True(path.IsEmpty);
    }

    [Fact]
    public void FindPath_OnEmptyMesh_ReturnsEmpty()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        var query = new TiledNavMeshQuery(mesh);
        NavPath3D path = query.FindPath(Vector3.Zero, Vector3.One);
        Assert.True(path.IsEmpty);
    }

    [Fact]
    public void LoadTile_FindPathWithinTile_ReturnsValidPath()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 3u);
        Assert.Equal(10f, mesh.TileSize);
        Assert.Equal(3u, mesh.AgentTypeId);
        ulong genBefore = mesh.Generation;
        Assert.Equal(0u, mesh.LoadedTileCount);
        Assert.Empty(mesh.LoadedTiles);
        Assert.Null(mesh.Bounds);
        Assert.False(mesh.HasStreamingConfig);
        Assert.Empty(mesh.PendingStreamingTiles);
        Assert.False(mesh.IsLoaded(new TileCoord(0, 0)));
        Assert.Null(mesh.Tile(new TileCoord(0, 0)));

        using var tile = NavMeshTile.FromBytes(TiledNavMeshFfiAvailability.BakeGridTile(0, 0));
        Assert.Equal(new TileCoord(0, 0), tile.Coord);
        Assert.True(tile.PolygonCount > 0u);
        mesh.LoadTile(tile);

        Assert.True(mesh.Generation > genBefore);
        Assert.Equal(1u, mesh.LoadedTileCount);
        Assert.Equal(new[] { new TileCoord(0, 0) }, mesh.LoadedTiles);
        Assert.NotNull(mesh.Bounds);
        Assert.True(mesh.IsLoaded(new TileCoord(0, 0)));
        using var fetched = mesh.Tile(new TileCoord(0, 0));
        Assert.NotNull(fetched);
        Assert.Equal(tile.PolygonCount, fetched!.PolygonCount);
        Assert.Equal(
            new[] { new TileCoord(0, 0) },
            mesh.QueryTilesInAabb(new Vector3(1f, -1f, 1f), new Vector3(9f, 1f, 9f)));

        using var query = new TiledNavMeshQuery(mesh);
        using var otherQuery = new TiledNavMeshQuery(mesh);
        query.SetAreaCost(3, 4.5f);
        Assert.Equal(4.5f, query.AreaCost(3));
        Assert.Equal(1.0f, otherQuery.AreaCost(3));
        var nearest = query.FindNearestPoly(new Vector3(5f, 0.5f, 5f), new Vector3(2f, 4f, 2f));
        Assert.NotNull(nearest);
        Assert.Equal(new TileCoord(0, 0), nearest!.Value.Poly.Tile);

        bool ok = query.TryFindPath(
            new Vector3(1.5f, 0f, 1.5f),
            new Vector3(8.5f, 0f, 8.5f),
            out NavPath3D path);
        Assert.True(ok);
        Assert.True(path.IsComplete);
        Assert.NotEmpty(path.Waypoints);
        Assert.True(path.TotalLength > 0f);
    }

    [Fact]
    public void LoadTile_FindPathAcrossTiles_TraversesPortals()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        using var t0 = NavMeshTile.FromBytes(TiledNavMeshFfiAvailability.BakeGridTile(0, 0));
        using var t1 = NavMeshTile.FromBytes(TiledNavMeshFfiAvailability.BakeGridTile(1, 0));
        mesh.LoadTile(t0);
        mesh.LoadTile(t1);

        var query = new TiledNavMeshQuery(mesh);
        bool ok = query.TryFindPath(
            new Vector3(1.5f, 0f, 5f),
            new Vector3(18.5f, 0f, 5f),
            out NavPath3D path);
        Assert.True(ok);
        Assert.True(path.IsComplete);
        Assert.True(path.TotalLength > 10f);
    }

    [Fact]
    public void FindPath_BufferDoublingRetry()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        for (int xt = 0; xt < 4; xt++)
        {
            using var tile = NavMeshTile.FromBytes(TiledNavMeshFfiAvailability.BakeGridTile(xt, 0));
            mesh.LoadTile(tile);
        }

        var query = new TiledNavMeshQuery(mesh);
        bool ok = query.TryFindPath(
            new Vector3(1.5f, 0f, 5f),
            new Vector3(38.5f, 0f, 5f),
            out NavPath3D path);
        Assert.True(ok);
        Assert.True(path.IsComplete);
        Assert.True(path.TotalLength > 30f);
    }

    [Fact]
    public void MethodAfterDispose_Throws()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        var mesh = new TiledNavMesh(10f, 0u);
        var query = new TiledNavMeshQuery(mesh);
        using var tile = NavMeshTile.FromBytes(TiledNavMeshFfiAvailability.BakeGridTile(0, 0));
        mesh.Dispose();
        Assert.Throws<ObjectDisposedException>(() => mesh.LoadTile(tile));
        Assert.Throws<ObjectDisposedException>(() => mesh.UnloadTile(new TileCoord(0, 0)));
        Assert.Throws<ObjectDisposedException>(() => query.TryFindPath(Vector3.Zero, Vector3.One, out _));
        Assert.Throws<ObjectDisposedException>(() => query.FindPath(Vector3.Zero, Vector3.One));
        Assert.Throws<ObjectDisposedException>(() => NavigationWorld3D.RegisterTiledNavMesh(0u, mesh));
    }

    [Fact]
    public void RegisterTiledNavMesh_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            using var mesh = new TiledNavMesh(10f, 0u);
            bool registered = NavigationWorld3D.RegisterTiledNavMesh(7u, mesh);
            Assert.True(registered, "register must succeed with a NavigationWorld pinned");

            bool unregistered = NavigationWorld3D.UnregisterTiledNavMesh(7u);
            Assert.True(unregistered, "unregister must remove the entry installed above");

            bool unregisteredAgain = NavigationWorld3D.UnregisterTiledNavMesh(7u);
            Assert.False(
                unregisteredAgain,
                "second unregister must return false (entry already removed)");
        }
        finally
        {
            byte ok = NativeTestFixtures.acacia_test_world_uninstall(worldHandle);
            Assert.NotEqual((byte)0, ok);
        }
    }

    [Fact]
    public void TiledNavMesh_Exposes_AgentRegistration_API()
    {
        var world = typeof(NavigationWorld3D);
        Assert.NotNull(world.GetMethod("RegisterTiledNavMesh", new[] { typeof(uint), typeof(TiledNavMesh) }));
        Assert.NotNull(world.GetMethod("UnregisterTiledNavMesh", new[] { typeof(uint) }));
    }

    [Fact]
    public void TiledNavMesh_Exposes_Streaming_API()
    {
        var t = typeof(TiledNavMesh);
        Assert.NotNull(t.GetMethod("SetStreamingPolicy", new[] { typeof(Vector3), typeof(float), typeof(int) }));
        Assert.NotNull(t.GetMethod(
            "SetStreamingPolicy",
            new[] { typeof(Vector3), typeof(float), typeof(int), typeof(TileRetryPolicy) }));
        Assert.NotNull(t.GetMethod("SetStreamingSource", new[] { typeof(TileSource) }));
        Assert.NotNull(t.GetMethod("TickStreaming", Type.EmptyTypes));
        var resultType = typeof(StreamingTickResult);
        Assert.NotNull(resultType.GetProperty("Loaded"));
        Assert.NotNull(resultType.GetProperty("Unloaded"));
        Assert.NotNull(resultType.GetProperty("Pending"));
        Assert.NotNull(resultType.GetProperty("Failed"));
        Assert.NotNull(resultType.GetProperty("ExcessInRange"));
        Assert.True(resultType.IsValueType, "StreamingTickResult should be a value type");
        var retryType = typeof(TileRetryPolicy);
        Assert.NotNull(retryType.GetProperty("MaxRetries"));
        Assert.NotNull(retryType.GetProperty("InitialBackoffMs"));
        Assert.NotNull(retryType.GetProperty("BackoffMultiplier"));
        Assert.NotNull(retryType.GetProperty("MaxBackoffMs"));
        Assert.True(retryType.IsValueType, "TileRetryPolicy should be a value type");
    }

    [Fact]
    public void SetStreamingPolicy_RejectsNegativeRadius()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            mesh.SetStreamingPolicy(Vector3.Zero, -1f, 4));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            mesh.SetStreamingPolicy(Vector3.Zero, float.NaN, 4));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            mesh.SetStreamingPolicy(Vector3.Zero, 1f, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            mesh.SetStreamingPolicy(new Vector3(float.NaN, 0f, 0f), 1f, 4));
    }

    [Fact]
    public void SetStreamingPolicy_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        mesh.SetStreamingPolicy(new Vector3(1f, 2f, 3f), 16f, 8);
    }

    [Fact]
    public void SetStreamingSource_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        mesh.SetStreamingSource(new FilesystemTileSource(Path.GetTempPath()));
        mesh.SetStreamingSource(new FilesystemTileSource(Path.GetTempPath(), "custom_{x}_{z}.atil"));
    }

    [Fact]
    public void SetStreamingSource_InvalidArgumentsThrow()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        Assert.Throws<ArgumentNullException>(() => mesh.SetStreamingSource(null!));
        Assert.Throws<ArgumentNullException>(() => new FilesystemTileSource(null!));
        Assert.Throws<ArgumentException>(() => new FilesystemTileSource(""));
        Assert.Throws<ArgumentException>(() => new FilesystemTileSource("   "));
        Assert.Throws<ArgumentException>(() => new FilesystemTileSource("/tmp", "   "));
    }

    [Fact]
    public void TickStreaming_OnEmptyPolicy_ReturnsZeroes()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        StreamingTickResult r = mesh.TickStreaming();
        Assert.Equal(0u, r.Loaded);
        Assert.Equal(0u, r.Unloaded);
        Assert.Equal(0u, r.Pending);
        Assert.Equal(0u, r.Failed);
        Assert.Equal(0u, r.ExcessInRange);
        Assert.True(r.IsSteadyState);
    }

    [Fact]
    public void SetStreamingPolicy_WithRetry_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        var retry = new TileRetryPolicy(
            maxRetries: 3u,
            initialBackoffMs: 50u,
            backoffMultiplier: 2.0f,
            maxBackoffMs: 1000u);
        mesh.SetStreamingPolicy(new Vector3(1f, 2f, 3f), 16f, 8, retry);
    }

    [Fact]
    public void SetStreamingPolicy_WithRetry_RejectsBadBackoffMultiplier()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        var bad = new TileRetryPolicy(1u, 100u, 0.5f, 5000u);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            mesh.SetStreamingPolicy(Vector3.Zero, 1f, 4, bad));
        var nanMult = new TileRetryPolicy(1u, 100u, float.NaN, 5000u);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            mesh.SetStreamingPolicy(Vector3.Zero, 1f, 4, nanMult));
        var badMaxBackoff = new TileRetryPolicy(1u, 100u, 2.0f, 50u);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            mesh.SetStreamingPolicy(Vector3.Zero, 1f, 4, badMaxBackoff));
    }

    [Fact]
    public void TileRetryPolicy_Default_MatchesNativeDefaults()
    {
        var d = TileRetryPolicy.Default;
        Assert.Equal(0u, d.MaxRetries);
        Assert.Equal(100u, d.InitialBackoffMs);
        Assert.Equal(2.0f, d.BackoffMultiplier);
        Assert.Equal(5000u, d.MaxBackoffMs);
    }

    [Fact]
    public void StreamingMethods_AfterDispose_Throw()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        var mesh = new TiledNavMesh(10f, 0u);
        mesh.Dispose();
        Assert.Throws<ObjectDisposedException>(() =>
            mesh.SetStreamingPolicy(Vector3.Zero, 1f, 1));
        Assert.Throws<ObjectDisposedException>(() =>
            mesh.SetStreamingSource(new FilesystemTileSource("/tmp")));
        Assert.Throws<ObjectDisposedException>(() => mesh.TickStreaming());
    }
}

internal static class TiledNavMeshFfiAvailability
{
    public static bool TiledIsAvailable => NativeFfiFixture.IsAvailable(
        "tiled-navmesh",
        "acacia_nav3d_tile_from_bytes",
        "acacia_nav3d_tile_destroy",
        "acacia_nav3d_tiled_create",
        "acacia_nav3d_tiled_destroy",
        "acacia_nav3d_tiled_get_tile_size",
        "acacia_nav3d_tiled_get_agent_type_id",
        "acacia_nav3d_tiled_get_generation",
        "acacia_nav3d_tiled_loaded_tile_count",
        "acacia_nav3d_tiled_loaded_tiles",
        "acacia_nav3d_tiled_is_loaded",
        "acacia_nav3d_tiled_get_tile",
        "acacia_nav3d_tiled_query_tiles_in_aabb",
        "acacia_nav3d_tiled_load_tile",
        "acacia_nav3d_tiled_unload_tile",
        "acacia_nav3d_tiled_query_create",
        "acacia_nav3d_tiled_query_destroy",
        "acacia_nav3d_tiled_query_set_area_cost",
        "acacia_nav3d_tiled_query_get_area_cost",
        "acacia_nav3d_tiled_query_find_nearest_poly",
        "acacia_nav3d_tiled_query_find_path",
        "acacia_nav3d_world_register_tiled",
        "acacia_nav3d_world_unregister_tiled",
        "acacia_nav3d_tiled_set_streaming_policy",
        "acacia_nav3d_tiled_set_streaming_policy_with_retry",
        "acacia_nav3d_tiled_set_filesystem_source",
        "acacia_nav3d_tiled_tick_streaming",
        "acacia_nav3d_tiled_bake_test_grid_tile",
        "acacia_nav3d_tiled_free_test_bytes",
        "acacia_error_get_last",
        "acacia_error_clear");

    public static bool BuilderIsAvailable => NativeFfiFixture.IsAvailable(
        "navmesh.builder",
        "acacia_nav3d_builder_create",
        "acacia_nav3d_builder_destroy",
        "acacia_nav3d_builder_clear",
        "acacia_nav3d_builder_add_surface",
        "acacia_nav3d_builder_add_obstacle",
        "acacia_nav3d_builder_add_area_modifier",
        "acacia_nav3d_builder_add_off_mesh_link",
        "acacia_nav3d_builder_set_progress_callback",
        "acacia_nav3d_builder_bake",
        "acacia_nav3d_builder_bake_async",
        "acacia_nav3d_bake_handle_is_complete",
        "acacia_nav3d_bake_handle_try_take",
        "acacia_nav3d_bake_handle_destroy",
        "acacia_nav3d_builder_rebake_region",
        "acacia_nav3d_builder_bake_tiled",
        "acacia_nav3d_bake_tiled_count",
        "acacia_nav3d_bake_tiled_get_tile",
        "acacia_nav3d_bake_tiled_copy_bytes",
        "acacia_nav3d_bake_tiled_destroy",
        "acacia_nav3d_tile_from_bytes",
        "acacia_nav3d_tile_destroy",
        "acacia_nav3d_tiled_create",
        "acacia_nav3d_tiled_load_tile",
        "acacia_nav3d_tiled_destroy",
        "acacia_nav3d_tiled_query_create",
        "acacia_nav3d_tiled_query_destroy",
        "acacia_nav3d_tiled_query_find_path",
        "acacia_error_get_last",
        "acacia_error_clear");

    /// <summary>
    /// Produce ATIL-encoded bytes for a 10x10 walkable grid tile at the given
    /// tile coordinate. Backed by the Rust-side
    /// <c>acacia_nav3d_tiled_bake_test_grid_tile</c> helper. Only callable when
    /// <see cref="TiledIsAvailable"/> is true.
    /// </summary>
    public static byte[] BakeGridTile(int tileX, int tileZ)
    {
        IntPtr lenStorage = Marshal.AllocHGlobal(sizeof(uint));
        try
        {
            Marshal.WriteInt32(lenStorage, 0);
            IntPtr ptr = NativeTestFixtures.acacia_nav3d_tiled_bake_test_grid_tile(
                tileX,
                tileZ,
                lenStorage);
            uint length = (uint)Marshal.ReadInt32(lenStorage);
            if (ptr == IntPtr.Zero || length == 0)
                throw new InvalidOperationException(
                    $"acacia_nav3d_tiled_bake_test_grid_tile failed at ({tileX},{tileZ})");
            var buffer = new byte[length];
            Marshal.Copy(ptr, buffer, 0, (int)length);
            NativeTestFixtures.acacia_nav3d_tiled_free_test_bytes(ptr, length);
            return buffer;
        }
        finally
        {
            Marshal.FreeHGlobal(lenStorage);
        }
    }
}
