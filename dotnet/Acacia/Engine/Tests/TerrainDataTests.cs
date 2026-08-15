using System;

using Acacia.Engine.Terrain3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class TerrainDataTests
{
    [Fact]
    public void LoadedFromHeader_RejectsNonPowerOfTwoPlusOneHeightmapResolution()
    {
        Assert.Throws<ArgumentException>(
            () => TerrainData.LoadedFromHeader(
                1,
                1,
                64.0f,
                0.0f,
                10.0f,
                512,
                513,
                HeightmapFormat.R16Unorm));
    }

    [Fact]
    public void LoadedFromHeader_AcceptsPowerOfTwoPlusOneHeightmapResolution()
    {
        TerrainData data = TerrainData.LoadedFromHeader(
            1,
            1,
            64.0f,
            0.0f,
            10.0f,
            513,
            513,
            HeightmapFormat.R16Unorm);

        Assert.Equal(513, data.HeightmapResolution);
    }
}
