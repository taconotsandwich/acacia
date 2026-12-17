using System.Text.Json;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class LightmapUVImportSettingsTests
{
    [Fact]
    public void DefaultsDisableGenerationAndUseTexelPadding()
    {
        var settings = new LightmapUVImportSettings();
        Assert.False(settings.GenerateLightmapUVs);
        Assert.Equal(4u, settings.PaddingTexels);
        Assert.Equal(1024u, settings.Resolution);
    }

    [Fact]
    public void SettingsRoundTripThroughTheImporterFieldNames()
    {
        var settings = new LightmapUVImportSettings
        {
            GenerateLightmapUVs = true,
            PaddingTexels = 8,
            Resolution = 256,
        };
        string json = JsonSerializer.Serialize(settings);
        using var document = JsonDocument.Parse(json);
        Assert.True(document.RootElement.GetProperty("generate_lightmap_uvs").GetBoolean());
        Assert.Equal(8u, document.RootElement.GetProperty("lightmap_uv_padding").GetUInt32());
        Assert.Equal(256u, document.RootElement.GetProperty("lightmap_uv_resolution").GetUInt32());
        Assert.Equal(settings, JsonSerializer.Deserialize<LightmapUVImportSettings>(json));
    }
}
