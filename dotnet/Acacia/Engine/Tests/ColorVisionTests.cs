using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public class ColorVisionTests
{
    private static bool NativeColorVisionAvailable() =>
        NativeFfiFixture.IsAvailable(
            "rendering.color-vision",
            "acacia_test_world_install",
            "acacia_test_world_uninstall",
            "acacia_color_vision_get_deficiency",
            "acacia_color_vision_set_deficiency",
            "acacia_color_vision_get_mode",
            "acacia_color_vision_set_mode",
            "acacia_color_vision_get_strength",
            "acacia_color_vision_set_strength",
            "acacia_error_get_last",
            "acacia_error_clear"
        );

    [Fact]
    public void ChoicesTheFilterRefusesAreRejectedBeforeTheNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => ColorVision.Deficiency = (ColorVisionDeficiency)3);
        Assert.Throws<ArgumentOutOfRangeException>(() => ColorVision.Mode = (ColorVisionMode)(-1));
        foreach (
            float strength in new[] { 1.5f, -0.5f, -1f, float.NaN, float.PositiveInfinity, float.NegativeInfinity }
        )
            Assert.Throws<ArgumentOutOfRangeException>(() => ColorVision.Strength = strength);
    }

    [Fact]
    public void TheEnumValuesAreTheIndicesTheNativeFilterCounts()
    {
        Assert.Equal(new[] { 0, 1, 2 }, Enum.GetValues<ColorVisionDeficiency>().Select(deficiency => (int)deficiency));
        Assert.Equal(new[] { "Protanopia", "Deuteranopia", "Tritanopia" }, Enum.GetNames<ColorVisionDeficiency>());
        Assert.Equal(new[] { 0, 1, 2 }, Enum.GetValues<ColorVisionMode>().Select(mode => (int)mode));
        Assert.Equal(new[] { "Off", "Simulate", "Correct" }, Enum.GetNames<ColorVisionMode>());
    }

    [Fact]
    public void AnOptionsMenuSetsTheFilterOverTheAuthoredOne()
    {
        if (!NativeColorVisionAvailable())
            return;

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            Assert.Null(ColorVision.Deficiency);
            Assert.Null(ColorVision.Mode);
            Assert.Null(ColorVision.Strength);

            ColorVision.Deficiency = ColorVisionDeficiency.Tritanopia;
            ColorVision.Mode = ColorVisionMode.Correct;
            ColorVision.Strength = 0.25f;
            Assert.Equal(ColorVisionDeficiency.Tritanopia, ColorVision.Deficiency);
            Assert.Equal(ColorVisionMode.Correct, ColorVision.Mode);
            Assert.Equal(0.25f, ColorVision.Strength);

            ColorVision.Deficiency = ColorVisionDeficiency.Protanopia;
            ColorVision.Mode = ColorVisionMode.Off;
            ColorVision.Strength = 0f;
            Assert.Equal(ColorVisionDeficiency.Protanopia, ColorVision.Deficiency);
            Assert.Equal(ColorVisionMode.Off, ColorVision.Mode);
            Assert.Equal(0f, ColorVision.Strength);

            ColorVision.Deficiency = null;
            ColorVision.Mode = null;
            ColorVision.Strength = null;
            Assert.Null(ColorVision.Deficiency);
            Assert.Null(ColorVision.Mode);
            Assert.Null(ColorVision.Strength);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }
}
