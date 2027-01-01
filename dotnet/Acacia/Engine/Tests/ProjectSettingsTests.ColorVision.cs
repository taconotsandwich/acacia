using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void AcaciaRenderPipelineAsset_ReadsTheProjectColorVisionFilter()
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://render_pipeline",
            "type = \"acacia.render.renderpipeline\"\ncolor_vision_deficiency = 1\ncolor_vision_mode = 2\n"
                + "color_vision_strength = 0.5"
        );

        var settings = ProjectSettings.Get<AcaciaRenderPipelineAsset>();

        Assert.Equal(ColorVisionDeficiency.Deuteranopia, settings.ColorVisionDeficiency);
        Assert.Equal(ColorVisionMode.Correct, settings.ColorVisionMode);
        Assert.Equal(0.5f, settings.ColorVisionStrength);
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_StartsWithTheColorVisionFilterOffAndRejectsInvalidValues()
    {
        var settings = new AcaciaRenderPipelineAsset();

        Assert.Equal(ColorVisionMode.Off, settings.ColorVisionMode);
        Assert.Equal(ColorVisionDeficiency.Protanopia, settings.ColorVisionDeficiency);
        Assert.Equal(1.0f, settings.ColorVisionStrength);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.ColorVisionMode = (ColorVisionMode)3);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.ColorVisionDeficiency = (ColorVisionDeficiency)3);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.ColorVisionStrength = 1.5f);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.ColorVisionStrength = -0.5f);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.ColorVisionStrength = float.NaN);
        settings.ColorVisionStrength = 0.0f;
        Assert.Equal(0.0f, settings.ColorVisionStrength);
    }
}
