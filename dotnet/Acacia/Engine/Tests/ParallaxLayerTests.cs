using System.Numerics;
using Acacia.Engine.Rendering2D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ParallaxLayerTests
{
    [Fact]
    public void ErrorOrdinalsMatchNativeContract()
    {
        Assert.Equal(
            new byte[] { 0, 1, 2, 3 },
            new[]
            {
                ParallaxLayerError.ScrollFactorOutOfRange,
                ParallaxLayerError.RepeatSizeOutOfRange,
                ParallaxLayerError.AutoscrollOutOfRange,
                ParallaxLayerError.InvalidClock,
            }.Select(value => (byte)value)
        );
    }

    [Fact]
    public void AddReadWriteEnableRemoveAndValidationExceptionsRoundTripThroughNative()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering2d.parallax_layer",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_entity_create",
                "acacia_component_exists",
                "acacia_component_get_enabled",
                "acacia_component_set_enabled",
                "acacia_parallax_layer_add",
                "acacia_parallax_layer_remove",
                "acacia_parallax_layer_get",
                "acacia_parallax_layer_set",
                "acacia_parallax_layer_get_clock",
                "acacia_parallax_layer_set_clock",
                "acacia_parallax_layer_last_error",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            Entity entity = NativeMethods.acacia_entity_create();
            Assert.Throws<InvalidOperationException>(() => ParallaxLayer.Of(entity));

            ParallaxLayer layer = ParallaxLayer.Add(entity);
            Assert.Same(layer, ParallaxLayer.Of(entity));
            Assert.True(layer.Enabled);
            Assert.Equal(Vector2.One, layer.ScrollFactor);
            Assert.Equal(Vector2.Zero, layer.RepeatSize);
            Assert.Equal(Vector2.Zero, layer.Autoscroll);
            Assert.Equal("game", layer.Clock);

            layer.ScrollFactor = new Vector2(0.25f, 1.5f);
            layer.RepeatSize = new Vector2(128f, 64f);
            layer.Autoscroll = new Vector2(-12f, 4f);
            layer.Clock = "real";
            layer.Enabled = false;

            Assert.Equal(new Vector2(0.25f, 1.5f), layer.ScrollFactor);
            Assert.Equal(new Vector2(128f, 64f), layer.RepeatSize);
            Assert.Equal(new Vector2(-12f, 4f), layer.Autoscroll);
            Assert.Equal("real", layer.Clock);
            Assert.False(layer.Enabled);

            var badScroll = Assert.Throws<ParallaxLayerException>(() =>
                layer.ScrollFactor = new Vector2(float.NaN, 1f)
            );
            Assert.Equal(ParallaxLayerError.ScrollFactorOutOfRange, badScroll.Error);

            var badRepeat = Assert.Throws<ParallaxLayerException>(() => layer.RepeatSize = new Vector2(-1f, 0f));
            Assert.Equal(ParallaxLayerError.RepeatSizeOutOfRange, badRepeat.Error);

            var badAuto = Assert.Throws<ParallaxLayerException>(() =>
                layer.Autoscroll = new Vector2(float.PositiveInfinity, 0f)
            );
            Assert.Equal(ParallaxLayerError.AutoscrollOutOfRange, badAuto.Error);

            var badClock = Assert.Throws<ParallaxLayerException>(() => layer.Clock = "");
            Assert.Equal(ParallaxLayerError.InvalidClock, badClock.Error);

            Assert.Throws<ArgumentNullException>(() => layer.Clock = null!);

            // Rejected writes preserve previous values.
            Assert.Equal(new Vector2(0.25f, 1.5f), layer.ScrollFactor);
            Assert.Equal(new Vector2(128f, 64f), layer.RepeatSize);
            Assert.Equal(new Vector2(-12f, 4f), layer.Autoscroll);
            Assert.Equal("real", layer.Clock);

            ParallaxLayer.Remove(entity);
            Assert.Throws<InvalidOperationException>(() => ParallaxLayer.Of(entity));
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }
}
