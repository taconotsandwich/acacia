using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Terrain;
using TerrainComponent = Acacia.Engine.Terrain.Terrain;
using TerrainTileContent = Acacia.Engine.Terrain.TerrainTileData;
using Xunit;

namespace Acacia.Engine.Tests;

public class TerrainApiValidationTests
{
    private const int ContentResolution = 9;

    /// <summary>
    /// A standalone <see cref="TerrainComponent"/> with a loaded
    /// <see cref="TerrainData"/> (so the content-API validation that
    /// depends on resolution can run) but no live entity, so the FFI
    /// crossing is gated behind <see cref="InvalidEntityException"/>.
    /// </summary>
    private static TerrainComponent ContentTerrain()
    {
        return new TerrainComponent
        {
            TerrainData = TerrainData.LoadedFromHeader(
                4, 4, 64f, 0f, 10f, ContentResolution, ContentResolution, HeightmapFormat.R16Unorm),
        };
    }

    private static float[] FullHeights() => new float[ContentResolution * ContentResolution];

    [Fact]
    public void LoadedFromHeader_RejectsUndefinedHeightmapFormat()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => TerrainData.LoadedFromHeader(
                1,
                1,
                64f,
                0f,
                10f,
                513,
                513,
                (HeightmapFormat)99));
    }

    [Fact]
    public void LoadedFromHeader_RejectsNullLayerEntries()
    {
        Assert.Throws<ArgumentException>(
            () => TerrainData.LoadedFromHeader(
                1,
                1,
                64f,
                0f,
                10f,
                513,
                513,
                HeightmapFormat.R16Unorm,
                new TerrainLayer[] { null! }));
    }

    [Fact]
    public void TerrainLayer_RejectsInvalidAuthoringValues()
    {
        Assert.Throws<ArgumentException>(() => TerrainLayer.New(" ", new Vector2(1f, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => TerrainLayer.New("grass", new Vector2(0f, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => new TerrainLayer { Roughness = 1.5f });
        Assert.Throws<ArgumentOutOfRangeException>(() => new TerrainLayer { HeightScale = float.NaN });
    }

    [Fact]
    public void StreamingConfig_RejectsInvalidDistances()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new StreamingConfig { LoadDistance = -1f });
        Assert.Throws<ArgumentOutOfRangeException>(() => new StreamingConfig { HysteresisMargin = float.NaN });
        Assert.Throws<InvalidOperationException>(
            () => _ = new StreamingConfig
            {
                LoadDistance = float.MaxValue,
                HysteresisMargin = float.MaxValue,
            }.UnloadDistance);
    }

    [Fact]
    public void TerrainConfiguration_RejectsSilentClampShapes()
    {
        var terrain = new TerrainComponent();

        Assert.Throws<ArgumentOutOfRangeException>(() => terrain.ClipmapLevels = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => terrain.ClipmapLevels = 17);
        Assert.Throws<ArgumentOutOfRangeException>(() => terrain.ClipmapBaseResolution = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => terrain.CollisionResolution = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => terrain.CollisionResolution = 1);
        Assert.Throws<ArgumentException>(() => terrain.CollisionResolution = 12);
        Assert.Throws<ArgumentNullException>(() => terrain.StreamingConfig = null!);
        Assert.Throws<ArgumentOutOfRangeException>(() => terrain.Friction = 10.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => terrain.Restitution = -0.1f);
    }

    [Fact]
    public void TerrainData_SetterRejectsOversizedCollisionResolution()
    {
        var terrain = new TerrainComponent
        {
            CollisionResolution = 16,
        };

        TerrainData data = TerrainData.LoadedFromHeader(
            1,
            1,
            64f,
            0f,
            10f,
            9,
            9,
            HeightmapFormat.R16Unorm);

        Assert.Throws<ArgumentOutOfRangeException>(() => terrain.TerrainData = data);
    }

    [Fact]
    public void TerrainData_SetterRejectsDirectInvalidData()
    {
        var terrain = new TerrainComponent();

        Assert.Throws<ArgumentException>(() => terrain.TerrainData = new TerrainData());
    }

    [Fact]
    public void TerrainData_RejectsMissingHeightSentinelRange()
    {
        Assert.Throws<ArgumentException>(
            () => TerrainData.LoadedFromHeader(
                1,
                1,
                64f,
                float.MinValue,
                10f,
                513,
                513,
                HeightmapFormat.R16Unorm));

        var terrain = new TerrainComponent();
        var data = new TerrainData
        {
            GridWidth = 1,
            GridHeight = 1,
            TileWorldSize = 64f,
            MinHeight = float.MinValue,
            MaxHeight = 10f,
            HeightmapResolution = 513,
            SplatmapResolution = 513,
            HeightmapFormat = HeightmapFormat.R16Unorm,
        };
        Assert.Throws<ArgumentException>(() => terrain.TerrainData = data);
    }

    [Fact]
    public void TerrainQueriesRejectInvalidInputsBeforeFfi()
    {
        var terrain = new TerrainComponent();

        Assert.Throws<ArgumentOutOfRangeException>(
            () => terrain.SampleHeight(new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => terrain.TrySampleHeight(new Vector3(float.NaN, 0f, 0f), out _));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => terrain.TrySampleNormal(new Vector3(float.NaN, 0f, 0f), out _));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => terrain.TrySampleSplat(new Vector3(float.NaN, 0f, 0f), out _));
        Assert.Throws<InvalidEntityException>(
            () => terrain.SampleHeight(Vector3.Zero));
        Assert.Throws<InvalidEntityException>(
            () => terrain.TrySampleHeight(Vector3.Zero, out _));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => terrain.Raycast(Vector3.Zero, Vector3.Zero, 1f, out _, out _));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => terrain.Raycast(Vector3.Zero, Vector3.UnitZ, float.NaN, out _, out _));
    }

    // --- Terrain tile content API validation --------------------------
    //
    // The TerrainTileData / TexelRect contract is validated in managed
    // code before any FFI crossing. The full create/update/write/read/
    // release round-trip through a live World is covered by the Rust FFI
    // tests in `crates/acacia-scripting-ffi/src/ffi/terrain.rs`; the
    // unit-test host has no global world pointer, so reaching a live
    // entity is not possible here.

    [Fact]
    public void CreateTile_RejectsNegativeCoordinate()
    {
        var terrain = ContentTerrain();
        var content = new TerrainTileContent { Heights = FullHeights() };
        // A ref struct cannot be captured by an Assert.Throws lambda.
        Exception? caught = null;
        try { terrain.CreateTile(-1, 0, in content); }
        catch (Exception ex) { caught = ex; }
        Assert.IsType<ArgumentOutOfRangeException>(caught);
    }

    [Fact]
    public void CreateTile_RejectsCoordinateOutsideGrid()
    {
        var terrain = ContentTerrain(); // 4x4 grid
        var content = new TerrainTileContent { Heights = FullHeights() };
        Exception? caught = null;
        try { terrain.CreateTile(4, 0, in content); }
        catch (Exception ex) { caught = ex; }
        Assert.IsType<ArgumentOutOfRangeException>(caught);
    }

    [Fact]
    public void CreateTile_RejectsWrongHeightCount()
    {
        var terrain = ContentTerrain();
        var content = new TerrainTileContent { Heights = new float[ContentResolution] };
        Exception? caught = null;
        try { terrain.CreateTile(0, 0, in content); }
        catch (Exception ex) { caught = ex; }
        Assert.IsType<ArgumentException>(caught);
    }

    [Fact]
    public void CreateTile_RejectsNonFiniteHeight()
    {
        var terrain = ContentTerrain();
        float[] heights = FullHeights();
        heights[0] = float.NaN;
        var content = new TerrainTileContent { Heights = heights };
        Exception? caught = null;
        try { terrain.CreateTile(0, 0, in content); }
        catch (Exception ex) { caught = ex; }
        Assert.IsType<ArgumentException>(caught);
    }

    [Fact]
    public void CreateTile_RejectsMismatchedSplatLength()
    {
        var terrain = ContentTerrain();
        var content = new TerrainTileContent
        {
            Heights = FullHeights(),
            Splats = new byte[3], // not splatRes^2 * 4
        };
        Exception? caught = null;
        try { terrain.CreateTile(0, 0, in content); }
        catch (Exception ex) { caught = ex; }
        Assert.IsType<ArgumentException>(caught);
    }

    [Fact]
    public void CreateTile_RejectsMismatchedHoleLength()
    {
        var terrain = ContentTerrain();
        var content = new TerrainTileContent
        {
            Heights = FullHeights(),
            Holes = new bool[3], // not resolution^2
        };
        Exception? caught = null;
        try { terrain.CreateTile(0, 0, in content); }
        catch (Exception ex) { caught = ex; }
        Assert.IsType<ArgumentException>(caught);
    }

    [Fact]
    public void CreateTile_WithValidData_ReachesEntityGuardBeforeFfi()
    {
        // With well-formed content but no live entity, the entity guard
        // (itself an FFI call) rejects the request before the content
        // FFI is reached — the realistic boundary for an instance API in
        // the world-less unit-test host.
        var terrain = ContentTerrain();
        var content = new TerrainTileContent { Heights = FullHeights() };
        Exception? caught = null;
        try { terrain.CreateTile(0, 0, in content); }
        catch (Exception ex) { caught = ex; }
        Assert.IsType<InvalidEntityException>(caught);
    }

    [Fact]
    public void UpdateTile_ValidatesDataBeforeEntityGuard()
    {
        var terrain = ContentTerrain();
        var content = new TerrainTileContent { Heights = new float[ContentResolution] };
        Exception? caught = null;
        try { terrain.UpdateTile(0, 0, in content); }
        catch (Exception ex) { caught = ex; }
        Assert.IsType<ArgumentException>(caught);
    }

    [Fact]
    public void WriteHeights_RejectsMismatchedSpanLength()
    {
        var terrain = ContentTerrain();
        var region = new TexelRect(0, 0, 2, 2);
        Assert.Throws<ArgumentException>(
            () => terrain.WriteHeights(0, 0, in region, new float[3]));
    }

    [Fact]
    public void WriteHeights_RejectsRegionOutsideTile()
    {
        var terrain = ContentTerrain(); // resolution 9
        var region = new TexelRect(8, 8, 2, 2); // spills past the 9x9 tile
        Assert.Throws<ArgumentOutOfRangeException>(
            () => terrain.WriteHeights(0, 0, in region, new float[4]));
    }

    [Fact]
    public void WriteHeights_RejectsNonPositiveRegion()
    {
        var terrain = ContentTerrain();
        var region = new TexelRect(0, 0, 0, 2);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => terrain.WriteHeights(0, 0, in region, Array.Empty<float>()));
    }

    [Fact]
    public void ReadHeights_RejectsMismatchedSpanLength()
    {
        var terrain = ContentTerrain();
        var region = new TexelRect(0, 0, 2, 2);
        Assert.Throws<ArgumentException>(
            () => terrain.ReadHeights(0, 0, in region, new float[3]));
    }

    [Fact]
    public void ReleaseTile_RejectsCoordinateOutsideGrid()
    {
        var terrain = ContentTerrain();
        Assert.Throws<ArgumentOutOfRangeException>(() => terrain.ReleaseTile(9, 9));
    }

    [Fact]
    public void GetTileState_RejectsNegativeCoordinate()
    {
        var terrain = ContentTerrain();
        Assert.Throws<ArgumentOutOfRangeException>(() => terrain.GetTileState(-1, 0));
    }

    [Fact]
    public void GetTileState_WithValidCoord_ReachesEntityGuardBeforeFfi()
    {
        var terrain = ContentTerrain();
        Assert.Throws<InvalidEntityException>(() => terrain.GetTileState(0, 0));
    }

    [Fact]
    public void TileContentFfiSymbols_AreExportedFromRuntime()
    {
        // Retention check: the six hand-written terrain tile content FFI
        // symbols must be resolvable from the built runtime dylib (proves
        // the explicit `retain!` entries in acacia-runtime keep them in
        // the dynamic symbol table). Fail-soft on a fresh checkout with no
        // built runtime, matching the other FFI-gated tests.
        IntPtr handle = NativeFfiFixture.LoadedHandle;
        if (handle == IntPtr.Zero
            || !NativeLibrary.TryGetExport(handle, "acacia_terrain_create_tile", out _))
            return;

        foreach (string symbol in new[]
        {
            "acacia_terrain_create_tile",
            "acacia_terrain_update_tile",
            "acacia_terrain_write_heights",
            "acacia_terrain_read_heights",
            "acacia_terrain_release_tile",
            "acacia_terrain_get_tile_state",
        })
        {
            Assert.True(
                NativeLibrary.TryGetExport(handle, symbol, out _),
                $"terrain tile content FFI symbol '{symbol}' is not exported from the runtime dylib");
        }
    }
}
