using System.Numerics;
using Acacia.Engine.Rendering2D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class SpriteRendererTests
{
    [Fact]
    public void EnumAndErrorOrdinalsMatchNativeContract()
    {
        Assert.Equal(
            new byte[] { 0, 1, 2 },
            new[] { SpriteDrawMode.Simple, SpriteDrawMode.Sliced, SpriteDrawMode.Tiled }.Select(value => (byte)value)
        );
        Assert.Equal(
            new byte[] { 0, 1, 2 },
            new[] { SpriteFilterMode.Atlas, SpriteFilterMode.Nearest, SpriteFilterMode.Linear }.Select(value =>
                (byte)value
            )
        );
        Assert.Equal((byte)0, (byte)SpriteRendererError.InvalidSize);
    }

    [Fact]
    public void DrawModeSizeFilterModeAndValidationExceptionRoundTripThroughNative()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering2d.sprite_renderer",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_entity_create",
                "acacia_sprite_renderer_add",
                "acacia_sprite_renderer_remove",
                "acacia_sprite_renderer_get_draw_mode",
                "acacia_sprite_renderer_set_draw_mode",
                "acacia_sprite_renderer_get_size",
                "acacia_sprite_renderer_set_size",
                "acacia_sprite_renderer_get_filter_mode",
                "acacia_sprite_renderer_set_filter_mode",
                "acacia_sprite_renderer_last_error",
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
            AssetRef<SpriteAsset> sprite = AssetRef<SpriteAsset>.From(Guid.NewGuid());
            SpriteRenderer renderer = SpriteRenderer.Add(entity, sprite);

            Assert.Equal(SpriteDrawMode.Simple, renderer.DrawMode);
            Assert.Equal(Vector2.One, renderer.Size);
            Assert.Equal(SpriteFilterMode.Atlas, renderer.FilterMode);

            renderer.DrawMode = SpriteDrawMode.Sliced;
            renderer.Size = new Vector2(4.5f, 2.25f);
            renderer.FilterMode = SpriteFilterMode.Nearest;

            Assert.Equal(SpriteDrawMode.Sliced, renderer.DrawMode);
            Assert.Equal(new Vector2(4.5f, 2.25f), renderer.Size);
            Assert.Equal(SpriteFilterMode.Nearest, renderer.FilterMode);

            renderer.DrawMode = SpriteDrawMode.Tiled;
            renderer.Size = Vector2.Zero;
            renderer.FilterMode = SpriteFilterMode.Linear;

            Assert.Equal(SpriteDrawMode.Tiled, renderer.DrawMode);
            Assert.Equal(Vector2.Zero, renderer.Size);
            Assert.Equal(SpriteFilterMode.Linear, renderer.FilterMode);

            foreach (
                Vector2 invalid in new[]
                {
                    new Vector2(-0.5f, 1f),
                    new Vector2(1f, -0.5f),
                    new Vector2(float.NaN, 1f),
                    new Vector2(1f, float.PositiveInfinity),
                }
            )
            {
                SpriteRendererException error = Assert.Throws<SpriteRendererException>(() => renderer.Size = invalid);
                Assert.Equal(SpriteRendererError.InvalidSize, error.Error);
            }

            Assert.Equal(Vector2.Zero, renderer.Size);

            SpriteRenderer.Remove(entity);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }
}
