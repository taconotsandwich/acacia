using System.Numerics;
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
        Assert.Throws<ArgumentOutOfRangeException>(() => new TiledNavMesh(0f, default));
    }

    [Fact]
    public void Constructor_WithNegativeTileSize_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new TiledNavMesh(-1f, default));
    }

    [Fact]
    public void Constructor_WithNaNTileSize_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new TiledNavMesh(float.NaN, default));
    }

    [Fact]
    public void Constructor_WithInfiniteTileSize_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new TiledNavMesh(float.PositiveInfinity, default));
    }

    [Fact]
    public void TiledNavMesh_Handles_Are_Disposable_And_TileSource_Is_Abstract()
    {
        Assert.Contains(typeof(IDisposable), typeof(TiledNavMesh).GetInterfaces());
        Assert.Contains(typeof(IDisposable), typeof(TiledNavMeshQuery).GetInterfaces());
        Assert.Contains(typeof(IDisposable), typeof(NavMeshTile).GetInterfaces());
        Assert.True(typeof(TileSource).IsAbstract);
        Assert.True(typeof(TileSource).IsAssignableFrom(typeof(FilesystemTileSource)));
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
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(64f, default);
        Assert.NotNull(mesh);
    }

    [Fact]
    public void Dispose_Twice_IsIdempotent()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        var mesh = new TiledNavMesh(32f, default);
        mesh.Dispose();
        var ex = Record.Exception(() => mesh.Dispose());
        Assert.Null(ex);
    }

    [Fact]
    public void NavMeshTile_FromBytes_WithEmptyBytes_Throws()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        Assert.Throws<ArgumentException>(() => NavMeshTile.FromBytes(ReadOnlySpan<byte>.Empty));
    }

    [Fact]
    public void NavMeshTile_FromBytes_WithInvalidBytes_Throws()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        byte[] garbage = { 0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x11, 0x22, 0x33 };
        Assert.Throws<ArgumentException>(() => NavMeshTile.FromBytes(garbage));
    }

    [Fact]
    public void UnloadTile_NonExistent_ReturnsFalse()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        Assert.False(mesh.UnloadTile(new TileCoord(123, 456)));
    }

    [Fact]
    public void TryFindPath_OnEmptyMesh_ReturnsFalseAndEmpty()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        var query = new TiledNavMeshQuery(mesh);
        bool ok = query.TryFindPath(Vector3.Zero, new Vector3(5f, 0f, 5f), out NavPath3D path);
        Assert.False(ok);
        Assert.True(path.IsEmpty);
    }

    [Fact]
    public void FindPath_OnEmptyMesh_ReturnsEmpty()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        var query = new TiledNavMeshQuery(mesh);
        NavPath3D path = query.FindPath(Vector3.Zero, Vector3.One);
        Assert.True(path.IsEmpty);
    }

    [Fact]
    public void LoadTile_FindPathWithinTile_ReturnsValidPath()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, new NavAgentTypeId(3));
        Assert.Equal(10f, mesh.TileSize);
        Assert.Equal(new NavAgentTypeId(3), mesh.AgentTypeId);
        ulong genBefore = mesh.Generation;
        Assert.Equal(0, mesh.LoadedTileCount);
        Assert.Empty(mesh.LoadedTiles);
        Assert.Null(mesh.Bounds);
        Assert.False(mesh.HasStreamingConfig);
        Assert.Empty(mesh.PendingStreamingTiles);
        Assert.False(mesh.IsLoaded(new TileCoord(0, 0)));
        Assert.Null(mesh.Tile(new TileCoord(0, 0)));

        using var tile = NavMeshTile.FromBytes(TiledNavMeshFfiAvailability.BakeGridTile(0, 0));
        Assert.Equal(new TileCoord(0, 0), tile.Coord);
        Assert.True(tile.PolygonCount > 0);
        mesh.LoadTile(tile);

        Assert.True(mesh.Generation > genBefore);
        Assert.Equal(1, mesh.LoadedTileCount);
        Assert.Equal(new[] { new TileCoord(0, 0) }, mesh.LoadedTiles);
        Assert.NotNull(mesh.Bounds);
        Assert.True(mesh.IsLoaded(new TileCoord(0, 0)));
        using var fetched = mesh.Tile(new TileCoord(0, 0));
        Assert.NotNull(fetched);
        Assert.Equal(tile.PolygonCount, fetched!.PolygonCount);
        Assert.Equal(
            new[] { new TileCoord(0, 0) },
            mesh.QueryTilesInAabb(new Vector3(1f, -1f, 1f), new Vector3(9f, 1f, 9f))
        );

        using var query = new TiledNavMeshQuery(mesh);
        using var otherQuery = new TiledNavMeshQuery(mesh);
        query.SetAreaCost(new NavAreaId(3), 4.5f);
        Assert.Equal(4.5f, query.AreaCost(new NavAreaId(3)));
        Assert.Equal(1.0f, otherQuery.AreaCost(new NavAreaId(3)));
        var nearest = query.FindNearestPoly(new Vector3(5f, 0.5f, 5f), new Vector3(2f, 4f, 2f));
        Assert.NotNull(nearest);
        Assert.Equal(new TileCoord(0, 0), nearest!.Value.Poly.Tile);
        Assert.Equal(
            Vector3.Distance(new Vector3(5f, 0.5f, 5f), nearest.Value.Position),
            nearest.Value.Distance,
            precision: 5
        );

        bool ok = query.TryFindPath(new Vector3(1.5f, 0f, 1.5f), new Vector3(8.5f, 0f, 8.5f), out NavPath3D path);
        Assert.True(ok);
        Assert.True(path.IsComplete);
        Assert.False(path.Waypoints.IsEmpty);
        Assert.True(path.TotalLength > 0f);
    }

    [Fact]
    public void LoadTile_FindPathAcrossTiles_TraversesPortals()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        using var t0 = NavMeshTile.FromBytes(TiledNavMeshFfiAvailability.BakeGridTile(0, 0));
        using var t1 = NavMeshTile.FromBytes(TiledNavMeshFfiAvailability.BakeGridTile(1, 0));
        mesh.LoadTile(t0);
        mesh.LoadTile(t1);

        var query = new TiledNavMeshQuery(mesh);
        bool ok = query.TryFindPath(new Vector3(1.5f, 0f, 5f), new Vector3(18.5f, 0f, 5f), out NavPath3D path);
        Assert.True(ok);
        Assert.True(path.IsComplete);
        Assert.True(path.TotalLength > 10f);
    }

    [Fact]
    public void FindPath_BufferDoublingRetry()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        for (int xt = 0; xt < 4; xt++)
        {
            using var tile = NavMeshTile.FromBytes(TiledNavMeshFfiAvailability.BakeGridTile(xt, 0));
            mesh.LoadTile(tile);
        }

        var query = new TiledNavMeshQuery(mesh);
        bool ok = query.TryFindPath(new Vector3(1.5f, 0f, 5f), new Vector3(38.5f, 0f, 5f), out NavPath3D path);
        Assert.True(ok);
        Assert.True(path.IsComplete);
        Assert.True(path.TotalLength > 30f);
    }

    [Fact]
    public void MethodAfterDispose_Throws()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        var mesh = new TiledNavMesh(10f, default);
        var query = new TiledNavMeshQuery(mesh);
        using var tile = NavMeshTile.FromBytes(TiledNavMeshFfiAvailability.BakeGridTile(0, 0));
        mesh.Dispose();
        Assert.Throws<ObjectDisposedException>(() => mesh.LoadTile(tile));
        Assert.Throws<ObjectDisposedException>(() => mesh.UnloadTile(new TileCoord(0, 0)));
        Assert.Throws<ObjectDisposedException>(() => query.TryFindPath(Vector3.Zero, Vector3.One, out _));
        Assert.Throws<ObjectDisposedException>(() => query.FindPath(Vector3.Zero, Vector3.One));
        Assert.Throws<ObjectDisposedException>(() => NavigationWorld3D.RegisterTiledNavMesh(default, mesh));
    }

    [Fact]
    public void RegisterTiledNavMesh_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            using var mesh = new TiledNavMesh(10f, default);
            Assert.Null(NavigationWorld3D.RegisterTiledNavMesh(new NavAgentTypeId(7), mesh));
            using var second = new TiledNavMesh(20f, default);
            using (TiledNavMesh? replaced = NavigationWorld3D.RegisterTiledNavMesh(new NavAgentTypeId(7), second))
            {
                Assert.NotNull(replaced);
                Assert.Equal(10f, replaced.TileSize);
            }
            Assert.Equal(10f, mesh.TileSize);

            NavAreaCosts.Set(default, new NavAreaId(3), 6f);
            using var priced = new TiledNavMeshQuery(mesh);
            Assert.Equal(6f, priced.AreaCost(new NavAreaId(3)));

            bool unregistered = NavigationWorld3D.UnregisterTiledNavMesh(new NavAgentTypeId(7));
            Assert.True(unregistered, "unregister must remove the entry installed above");

            bool unregisteredAgain = NavigationWorld3D.UnregisterTiledNavMesh(new NavAgentTypeId(7));
            Assert.False(unregisteredAgain, "second unregister must return false (entry already removed)");
        }
        finally
        {
            byte ok = NativeTestFixtures.acacia_test_world_uninstall(worldHandle);
            Assert.NotEqual((byte)0, ok);
        }
    }

    [Fact]
    public void Streaming_Tick_Result_And_Retry_Policy_Are_Value_Types()
    {
        Assert.True(typeof(StreamingTickResult).IsValueType, "StreamingTickResult should be a value type");
        Assert.True(typeof(TileRetryPolicy).IsValueType, "TileRetryPolicy should be a value type");
    }

    [Fact]
    public void SetStreamingPolicy_RejectsNegativeRadius()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        Assert.Throws<ArgumentOutOfRangeException>(() => mesh.SetStreamingPolicy(Vector3.Zero, -1f, 4));
        Assert.Throws<ArgumentOutOfRangeException>(() => mesh.SetStreamingPolicy(Vector3.Zero, float.NaN, 4));
        Assert.Throws<ArgumentOutOfRangeException>(() => mesh.SetStreamingPolicy(Vector3.Zero, 1f, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            mesh.SetStreamingPolicy(new Vector3(float.NaN, 0f, 0f), 1f, 4)
        );
    }

    [Fact]
    public void SetStreamingPolicy_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        mesh.SetStreamingPolicy(new Vector3(1f, 2f, 3f), 16f, 8);
    }

    [Fact]
    public void SetStreamingSource_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        mesh.SetStreamingSource(new FilesystemTileSource(Path.GetTempPath()));
        mesh.SetStreamingSource(new FilesystemTileSource(Path.GetTempPath(), "custom_{x}_{z}.atil"));
    }

    [Fact]
    public void SetStreamingSource_InvalidArgumentsThrow()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        Assert.Throws<ArgumentNullException>(() => mesh.SetStreamingSource(null!));
        Assert.Throws<ArgumentNullException>(() => new FilesystemTileSource(null!));
        Assert.Throws<ArgumentException>(() => new FilesystemTileSource(""));
        Assert.Throws<ArgumentException>(() => new FilesystemTileSource("   "));
        Assert.Throws<ArgumentException>(() => new FilesystemTileSource("/tmp", "   "));
    }

    [Fact]
    public void TickStreaming_OnEmptyPolicy_ReturnsZeroes()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        StreamingTickResult r = mesh.TickStreaming();
        Assert.Equal(0, r.Loaded);
        Assert.Equal(0, r.Unloaded);
        Assert.Equal(0, r.Pending);
        Assert.Equal(0, r.Failed);
        Assert.Equal(0, r.ExcessInRange);
        Assert.True(r.IsSteadyState);
    }

    [Fact]
    public void SetStreamingPolicy_WithRetry_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        var retry = new TileRetryPolicy(
            maxRetries: 3,
            initialBackoffMs: 50u,
            backoffMultiplier: 2.0f,
            maxBackoffMs: 1000u
        );
        mesh.SetStreamingPolicy(new Vector3(1f, 2f, 3f), 16f, 8, retry);
    }

    [Fact]
    public void SetStreamingPolicy_WithRetry_RejectsBadBackoffMultiplier()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        using var mesh = new TiledNavMesh(10f, default);
        var bad = new TileRetryPolicy(1, 100u, 0.5f, 5000u);
        Assert.Throws<ArgumentOutOfRangeException>(() => mesh.SetStreamingPolicy(Vector3.Zero, 1f, 4, bad));
        var nanMult = new TileRetryPolicy(1, 100u, float.NaN, 5000u);
        Assert.Throws<ArgumentOutOfRangeException>(() => mesh.SetStreamingPolicy(Vector3.Zero, 1f, 4, nanMult));
        var badMaxBackoff = new TileRetryPolicy(1, 100u, 2.0f, 50u);
        Assert.Throws<ArgumentOutOfRangeException>(() => mesh.SetStreamingPolicy(Vector3.Zero, 1f, 4, badMaxBackoff));
        var negative = new TileRetryPolicy(-1, 100u, 2.0f, 5000u);
        Assert.Throws<ArgumentOutOfRangeException>(() => mesh.SetStreamingPolicy(Vector3.Zero, 1f, 4, negative));
    }

    [Fact]
    public void TileRetryPolicy_Default_MatchesNativeDefaults()
    {
        var d = TileRetryPolicy.Default;
        Assert.Equal(0, d.MaxRetries);
        Assert.Equal(100u, d.InitialBackoffMs);
        Assert.Equal(2.0f, d.BackoffMultiplier);
        Assert.Equal(5000u, d.MaxBackoffMs);
    }

    [Fact]
    public void StreamingMethods_AfterDispose_Throw()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable)
            return;

        var mesh = new TiledNavMesh(10f, default);
        mesh.Dispose();
        Assert.Throws<ObjectDisposedException>(() => mesh.SetStreamingPolicy(Vector3.Zero, 1f, 1));
        Assert.Throws<ObjectDisposedException>(() => mesh.SetStreamingSource(new FilesystemTileSource("/tmp")));
        Assert.Throws<ObjectDisposedException>(() => mesh.TickStreaming());
    }
}
