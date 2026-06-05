using System.Numerics;
using Acacia.Engine.Terrain;
using TerrainComponent = Acacia.Engine.Terrain.Terrain;
using Xunit;

namespace Acacia.Engine.Tests;

public class TerrainApiValidationTests
{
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
}
