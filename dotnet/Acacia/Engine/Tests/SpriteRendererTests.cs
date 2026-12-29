using System.Numerics;
using Acacia.Editor.Testing;
using Acacia.Engine.Rendering2D;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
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
                "acacia_script_harness_install",
                "acacia_script_harness_uninstall",
                "acacia_script_harness_add_component",
                "acacia_node_create_with_dimension",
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

        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);
        SpriteRenderer renderer = harness.AddComponent<SpriteRenderer>(node);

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
    }
}
