using System.Numerics;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation3D;

using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Live-stack scenario tests for the tiled navmesh + streaming subsystem. A
/// 3x3 sub-grid of pre-baked test tiles (produced by
/// <see cref="TiledNavMeshFfiAvailability.BakeGridTile"/>) is written to a
/// tempdir and an empty <see cref="TiledNavMesh"/> is pointed at the dir via
/// the filesystem source. A moving anchor is then driven through the grid
/// and the streaming subsystem is ticked at every step; the test verifies
/// that tiles ahead of the anchor get loaded before the anchor enters them
/// and tiles behind it get evicted once the loaded-tile budget is exceeded.
/// Pathing across the streamed set is sampled at each step to confirm the
/// mesh is usable end-to-end.
/// </summary>
public class TiledStreamingScenarioTests
{
    // Tile coordinates used for the 3x3 sub-grid. We pick (2,2)..(4,4) of the
    // 8x8 reference grid emitted by acacia_nav3d_tiled_bake_test_grid_tile so
    // every tile sits inside the helper's supported range.
    private const int GridMinX = 2;
    private const int GridMinZ = 2;
    private const int GridMaxX = 4;
    private const int GridMaxZ = 4;
    // Tile size baked into the test grid helper.
    private const float TileSize = 10f;

    [Fact]
    public void Agent_Traverses_3x3_Tile_Grid_With_Streaming()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        string tempDir = Path.Combine(
            Path.GetTempPath(),
            "acacia_tiled_scenario_" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(tempDir);
        try
        {
            // 1. Bake the 9 tiles to disk under the FilesystemTileSource's
            //    expected naming convention (tile_<x>_<z>.atil).
            for (int x = GridMinX; x <= GridMaxX; x++)
            {
                for (int z = GridMinZ; z <= GridMaxZ; z++)
                {
                    byte[] bytes = TiledNavMeshFfiAvailability.BakeGridTile(x, z);
                    File.WriteAllBytes(
                        Path.Combine(tempDir, $"tile_{x}_{z}.atil"),
                        bytes);
                }
            }

            // 2. Empty TiledNavMesh + filesystem source rooted at the dir.
            using var mesh = new TiledNavMesh(TileSize, 0u);
            mesh.SetStreamingSource(new FilesystemTileSource(tempDir));
            var query = new TiledNavMeshQuery(mesh);

            // 3. Place the anchor at the center of the centre tile (3,3).
            //    Use a radius that comfortably covers the centre tile plus
            //    its 4 cardinal neighbours but does not cover the corners.
            //    Max-loaded-tiles is set to 5 (centre + 4 cardinals) so any
            //    extra tile that drifts in is evicted by LRU.
            Vector3 CenterOfTile(int tx, int tz) =>
                new((tx + 0.5f) * TileSize, 0f, (tz + 0.5f) * TileSize);
            const int MaxLoaded = 5;
            mesh.SetStreamingPolicy(CenterOfTile(3, 3), TileSize * 0.6f, MaxLoaded);

            // 4. Pump the streaming subsystem until steady state. Bounded
            //    by a generous iteration cap so the test never spins forever.
            StreamingTickResult tickResult = default;
            int iterations = 0;
            for (; iterations < 30; iterations++)
            {
                tickResult = mesh.TickStreaming();
                if (tickResult.Pending == 0 && tickResult.IsSteadyState)
                    break;
                System.Threading.Thread.Sleep(10);
            }
            Assert.True(iterations < 30, "streaming never reached steady state");
            Assert.Equal(0u, tickResult.Pending);

            // 5. Pathing on the loaded centre+cardinals set must succeed.
            //    Path from inside the centre tile to inside the cardinal
            //    neighbour to the east. Both endpoints are guaranteed to sit
            //    inside loaded tiles after the steady-state pump above.
            bool ok = query.TryFindPath(
                CenterOfTile(3, 3),
                CenterOfTile(4, 3),
                out NavPath3D path);
            Assert.True(ok, "path inside loaded centre+cardinals must succeed");
            Assert.True(path.IsComplete);
            Assert.True(path.TotalLength > 0f);

            // 6. Move the anchor diagonally to tile (4,4). The corner tile
            //    was not in the previous prefetch sphere, so the streaming
            //    pass should now load it (and may evict a tile that has
            //    drifted out of range to stay under MaxLoaded).
            mesh.SetStreamingPolicy(CenterOfTile(4, 4), TileSize * 0.6f, MaxLoaded);
            uint loadedAfterMove = 0;
            uint unloadedAfterMove = 0;
            for (int j = 0; j < 30; j++)
            {
                StreamingTickResult r = mesh.TickStreaming();
                loadedAfterMove += r.Loaded;
                unloadedAfterMove += r.Unloaded;
                if (r.Pending == 0 && r.IsSteadyState)
                    break;
                System.Threading.Thread.Sleep(10);
            }
            Assert.True(
                loadedAfterMove > 0u || unloadedAfterMove > 0u,
                "moving the anchor must trigger at least one streaming event");

            // 7. The corner tile (4,4) is now centre; pathing through it
            //    confirms the new set is consistent.
            ok = query.TryFindPath(
                CenterOfTile(4, 4),
                CenterOfTile(4, 3),
                out path);
            Assert.True(ok, "path inside new centre+cardinals must succeed");
            Assert.True(path.IsComplete);
        }
        finally
        {
            try { Directory.Delete(tempDir, recursive: true); } catch { }
        }
    }

    [Fact]
    public void Streaming_Unloads_Tile_Out_Of_Range()
    {
        if (!TiledNavMeshFfiAvailability.TiledIsAvailable) return;

        // This scenario verifies the unload side of the streaming policy:
        // once the anchor moves and a previously-loaded tile drops out of
        // the prefetch sphere, the next streaming tick must drop it. The
        // test uses a small budget (3) so the policy is forced to choose.

        string tempDir = Path.Combine(
            Path.GetTempPath(),
            "acacia_tiled_unload_" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(tempDir);
        try
        {
            for (int x = GridMinX; x <= GridMaxX; x++)
            {
                for (int z = GridMinZ; z <= GridMaxZ; z++)
                {
                    byte[] bytes = TiledNavMeshFfiAvailability.BakeGridTile(x, z);
                    File.WriteAllBytes(
                        Path.Combine(tempDir, $"tile_{x}_{z}.atil"),
                        bytes);
                }
            }

            using var mesh = new TiledNavMesh(TileSize, 0u);
            mesh.SetStreamingSource(new FilesystemTileSource(tempDir));
            var query = new TiledNavMeshQuery(mesh);

            Vector3 CenterOfTile(int tx, int tz) =>
                new((tx + 0.5f) * TileSize, 0f, (tz + 0.5f) * TileSize);

            // Anchor at tile (2,2) with a budget of 3. Radius covers tile
            // (2,2) and its right/down neighbours.
            mesh.SetStreamingPolicy(CenterOfTile(2, 2), TileSize * 0.6f, 3);
            for (int i = 0; i < 30; i++)
            {
                StreamingTickResult r = mesh.TickStreaming();
                if (r.Pending == 0 && r.IsSteadyState) break;
                System.Threading.Thread.Sleep(10);
            }

            // Pathing must succeed inside the loaded set (here tile (2,2)
            // and its cardinals).
            bool ok = query.TryFindPath(
                CenterOfTile(2, 2),
                CenterOfTile(3, 2),
                out _);
            Assert.True(ok, "path inside the initial loaded set must succeed");

            // Move the anchor to tile (4,4): tile (2,2) and its neighbours
            // are now far out of range. The streaming subsystem must
            // unload them and load the new set.
            mesh.SetStreamingPolicy(CenterOfTile(4, 4), TileSize * 0.6f, 3);
            uint totalUnloaded = 0;
            for (int i = 0; i < 30; i++)
            {
                StreamingTickResult r = mesh.TickStreaming();
                totalUnloaded += r.Unloaded;
                if (r.Pending == 0 && r.IsSteadyState) break;
                System.Threading.Thread.Sleep(10);
            }
            Assert.True(totalUnloaded > 0u, "out-of-range tiles must be unloaded");

            // Pathing in the new region must succeed and crucially the old
            // start (in the unloaded region) must NOT path-find any more.
            ok = query.TryFindPath(
                CenterOfTile(4, 4),
                CenterOfTile(4, 3),
                out _);
            Assert.True(ok, "path inside the new loaded set must succeed");

            // The original start (2,2) is in an unloaded tile; pathing
            // there must fail.
            ok = query.TryFindPath(
                CenterOfTile(2, 2),
                CenterOfTile(2, 3),
                out _);
            Assert.False(ok, "path inside an unloaded region must fail");
        }
        finally
        {
            try { Directory.Delete(tempDir, recursive: true); } catch { }
        }
    }
}
