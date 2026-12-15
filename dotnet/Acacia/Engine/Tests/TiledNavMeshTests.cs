using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation3D;

using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests for <see cref="TiledNavMesh"/>. Mirrors the convention used by
/// <see cref="CollectionsSpatialMapTests"/>: argument-validation and
/// reflective shape checks always run, but anything that reaches the
/// <c>acacia_nav3d_tiled_*</c> FFI is gated behind
/// <see cref="TiledNavMeshFfiAvailability.TiledIsAvailable"/> so optional local
/// runs stay green when the native library is not loaded into the test host. The
/// cross-crate Phase 9 integration suite hosts the FFI and exercises the
/// gated scenarios end-to-end.
/// </summary>
public class TiledNavMeshTests
{
    // ---------------------------------------------------------------------
    // Argument validation (no native calls)
    // ---------------------------------------------------------------------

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
        // NaN is not strictly greater than zero, so the wrapper rejects it
        // before reaching the native layer.
        Assert.Throws<ArgumentOutOfRangeException>(() => new TiledNavMesh(float.NaN, 0u));
    }

    [Fact]
    public void Constructor_WithInfiniteTileSize_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new TiledNavMesh(float.PositiveInfinity, 0u));
    }

    // ---------------------------------------------------------------------
    // Public surface
    // ---------------------------------------------------------------------

    [Fact]
    public void TiledNavMesh_Exposes_Public_API()
    {
        var t = typeof(TiledNavMesh);
        Assert.NotNull(t.GetConstructor(new[] { typeof(float), typeof(uint) }));
        Assert.NotNull(t.GetMethod("LoadTileFromBytes", new[] { typeof(ReadOnlySpan<byte>) }));
        Assert.NotNull(t.GetMethod("UnloadTile", new[] { typeof(int), typeof(int) }));
        Assert.NotNull(t.GetMethod("TryFindPath", new[] { typeof(Vector3), typeof(Vector3), typeof(NavPath3D).MakeByRefType() }));
        Assert.NotNull(t.GetMethod("FindPath", new[] { typeof(Vector3), typeof(Vector3) }));
        Assert.NotNull(t.GetMethod("Dispose"));
        Assert.Contains(typeof(IDisposable), t.GetInterfaces());
    }

    [Fact]
    public void TiledNavMesh_Is_Sealed_And_Public()
    {
        var t = typeof(TiledNavMesh);
        Assert.True(t.IsSealed);
        Assert.True(t.IsPublic);
    }

    // ---------------------------------------------------------------------
    // FFI round-trip scenarios (skip when native symbols are unavailable)
    // ---------------------------------------------------------------------

    [Fact]
    public void Constructor_WithValidArgs_CreatesHandle()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(64f, 0u);
        // Reaching this line proves the native handle was non-zero.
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
    public void LoadTileFromBytes_WithEmptyBytes_Throws()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        // Empty span is rejected by the wrapper before touching the FFI;
        // documenting the contract here.
        Assert.Throws<ArgumentException>(() => mesh.LoadTileFromBytes(ReadOnlySpan<byte>.Empty));
    }

    [Fact]
    public void LoadTileFromBytes_WithInvalidBytes_Throws()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        // Random bytes will fail to decode at the native layer; the wrapper
        // surfaces ERROR_INVALID_ARG as ArgumentException.
        byte[] garbage = { 0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x11, 0x22, 0x33 };
        Assert.Throws<ArgumentException>(() => mesh.LoadTileFromBytes(garbage));
    }

    [Fact]
    public void UnloadTile_NonExistent_ReturnsFalse()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        Assert.False(mesh.UnloadTile(123, 456));
    }

    [Fact]
    public void FindPath_OnEmptyMesh_ReturnsEmpty()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        // No tiles loaded -> no path; TryFindPath returns false and writes Empty.
        bool ok = mesh.TryFindPath(Vector3.Zero, new Vector3(5f, 0f, 5f), out NavPath3D path);
        Assert.False(ok);
        Assert.True(path.IsEmpty);
    }

    [Fact]
    public void FindPath_OnEmptyMesh_ThrowsViaFindPath()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        Assert.Throws<InvalidOperationException>(() => mesh.FindPath(Vector3.Zero, Vector3.One));
    }

    [Fact]
    public void LoadTileFromBytes_FindPathWithinTile_ReturnsValidPath()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        byte[] tile = TiledNavMeshFfiAvailability.BakeGridTile(0, 0);
        int x = mesh.LoadTileFromBytes(tile);
        Assert.Equal(0, x);

        bool ok = mesh.TryFindPath(
            new Vector3(1.5f, 0f, 1.5f),
            new Vector3(8.5f, 0f, 8.5f),
            out NavPath3D path);
        Assert.True(ok);
        Assert.True(path.IsComplete);
        Assert.NotEmpty(path.Waypoints);
        Assert.True(path.TotalLength > 0f);
    }

    [Fact]
    public void LoadTileFromBytes_FindPathAcrossTiles_TraversesPortals()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        // Two horizontally-adjacent tiles share an edge at world x=10.
        mesh.LoadTileFromBytes(TiledNavMeshFfiAvailability.BakeGridTile(0, 0));
        mesh.LoadTileFromBytes(TiledNavMeshFfiAvailability.BakeGridTile(1, 0));

        // Start in tile (0,0), goal in tile (1,0).
        bool ok = mesh.TryFindPath(
            new Vector3(1.5f, 0f, 5f),
            new Vector3(18.5f, 0f, 5f),
            out NavPath3D path);
        Assert.True(ok);
        Assert.True(path.IsComplete);
        Assert.True(path.TotalLength > 10f); // must cross the tile boundary
    }

    [Fact]
    public void FindPath_BufferDoublingRetry()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        // Lay down a 4x1 strip of tiles so the path is long enough to
        // exercise at least one capacity doubling (initial cap = 64).
        using var mesh = new TiledNavMesh(10f, 0u);
        for (int xt = 0; xt < 4; xt++)
            mesh.LoadTileFromBytes(TiledNavMeshFfiAvailability.BakeGridTile(xt, 0));

        bool ok = mesh.TryFindPath(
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
        mesh.Dispose();
        Assert.Throws<ObjectDisposedException>(() => mesh.LoadTileFromBytes(new byte[] { 1, 2, 3 }));
        Assert.Throws<ObjectDisposedException>(() => mesh.UnloadTile(0, 0));
        Assert.Throws<ObjectDisposedException>(() => mesh.TryFindPath(Vector3.Zero, Vector3.One, out _));
        Assert.Throws<ObjectDisposedException>(() => mesh.FindPath(Vector3.Zero, Vector3.One));
        Assert.Throws<ObjectDisposedException>(() => NavigationWorld3D.RegisterTiledNavMesh(0u, mesh));
    }

    [Fact]
    public void RegisterTiledNavMesh_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        // Pin a transient world (with a default NavigationWorld resource) on
        // this thread so register_tiled / unregister_tiled can reach a real
        // navigation world. The fixture lives only for the duration of this
        // test; pairing install/uninstall in a try/finally keeps the script
        // world pointer clean for the rest of the suite.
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

    // ---------------------------------------------------------------------
    // Streaming surface
    // ---------------------------------------------------------------------

    [Fact]
    public void TiledNavMesh_Exposes_Streaming_API()
    {
        var t = typeof(TiledNavMesh);
        Assert.NotNull(t.GetMethod("SetStreamingPolicy", new[] { typeof(Vector3), typeof(float), typeof(int) }));
        Assert.NotNull(t.GetMethod("SetStreamingPolicy", new[] { typeof(Vector3), typeof(float), typeof(int), typeof(TileRetryPolicy) }));
        Assert.NotNull(t.GetMethod("SetFilesystemSource", new[] { typeof(string) }));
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
        // Wrapper must throw if the native side rejects the policy. Valid
        // args should not throw.
        mesh.SetStreamingPolicy(new Vector3(1f, 2f, 3f), 16f, 8);
    }

    [Fact]
    public void SetFilesystemSource_RoundTrip()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        // Use the system tempdir; the call doesn't require the directory to
        // exist or contain real tiles -- it just installs the source.
        mesh.SetFilesystemSource(Path.GetTempPath());
    }

    [Fact]
    public void SetFilesystemSource_NullPathThrows()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        Assert.Throws<ArgumentNullException>(() => mesh.SetFilesystemSource(null!));
        Assert.Throws<ArgumentException>(() => mesh.SetFilesystemSource(""));
        Assert.Throws<ArgumentException>(() => mesh.SetFilesystemSource("   "));
    }

    [Fact]
    public void TickStreaming_OnEmptyPolicy_ReturnsZeroes()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        using var mesh = new TiledNavMesh(10f, 0u);
        // No policy/source installed -> Rust tick returns the default
        // counters and an `Ok` status.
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
            mesh.SetFilesystemSource("/tmp"));
        Assert.Throws<ObjectDisposedException>(() => mesh.TickStreaming());
    }
}

/// <summary>
/// Probe whether the <c>acacia_nav3d_tiled_*</c> FFI exports are loadable from
/// the current process. <see cref="NativeFfiFixture"/> tries to load
/// <c>libacacia_runtime</c> at module-initialiser time; when that succeeds
/// the probe below reports <c>true</c> and the gated tests exercise the FFI
/// end-to-end. When the dylib has not been built (fresh checkout) the probe
/// stays <c>false</c> and the gated tests short-circuit only in optional mode.
/// </summary>
internal static class TiledNavMeshFfiAvailability
{
    public static bool TiledIsAvailable => NativeFfiFixture.IsAvailable(
        "tiled-navmesh",
        "acacia_nav3d_tiled_create",
        "acacia_nav3d_tiled_destroy",
        "acacia_nav3d_tiled_load_tile_from_bytes",
        "acacia_nav3d_tiled_unload_tile",
        "acacia_nav3d_tiled_find_path",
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
        "acacia_nav3d_builder_add_obstacle_box",
        "acacia_nav3d_builder_add_obstacle_cylinder",
        "acacia_nav3d_builder_add_area_modifier",
        "acacia_nav3d_builder_add_off_mesh_link",
        "acacia_nav3d_builder_bake",
        "acacia_nav3d_builder_rebake_region",
        "acacia_nav3d_builder_bake_tiled",
        "acacia_nav3d_bake_tiled_count",
        "acacia_nav3d_bake_tiled_get_tile",
        "acacia_nav3d_bake_tiled_copy_bytes",
        "acacia_nav3d_bake_tiled_destroy",
        "acacia_nav3d_tiled_create",
        "acacia_nav3d_tiled_load_tile_from_bytes",
        "acacia_nav3d_tiled_destroy",
        "acacia_nav3d_tiled_find_path",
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
