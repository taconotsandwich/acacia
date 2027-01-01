#nullable enable

using System.Numerics;
using Acacia.Editor.Testing;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>What the engine refuses a rendering call with reaches the script as the call's own exception.</summary>
// The script harness runs with no other test beside it.
[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class RenderingExceptionTests
{
    [Fact]
    public void RefusedCallsThrowTheErrorOfTheirType()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering-exceptions",
                "acacia_rendering_last_error",
                "acacia_runtime_texture_create",
                "acacia_runtime_texture_set_pixel",
                "acacia_runtime_texture_get_pixel",
                "acacia_runtime_texture_set_pixels",
                "acacia_runtime_texture_get_pixels",
                "acacia_runtime_render_texture_get_width",
                "acacia_runtime_mesh_get_info",
                "acacia_line_renderer_get_position",
                "acacia_material_overrides_clear_all",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        using var harness = new ScriptHarness();

        // A color texture holds sRGB by default and takes the linear value a shader reads.
        using var texture = new RuntimeTexture(2, 1);
        texture.SetPixel(1, 0, new Color(0.5f, 0.5f, 0.5f).ToLinear());
        Assert.Equal(new byte[] { 128, 128, 128, 255 }, texture.GetPixels()[4..]);
        Assert.Equal(0.2140f, texture.GetPixel(1, 0).X, 0.005f);

        Assert.Equal(
            RuntimeTextureError.PixelOutOfBounds,
            Assert.Throws<RuntimeTextureException>(() => texture.SetPixel(2, 0, Vector4.One)).Error
        );
        Assert.Equal(
            RuntimeTextureError.DataLengthMismatch,
            Assert.Throws<RuntimeTextureException>(() => texture.SetPixels(new byte[3])).Error
        );
        Assert.Equal(
            RuntimeRenderTextureError.InvalidHandle,
            Assert
                .Throws<RuntimeRenderTextureException>(() =>
                    _ = RuntimeRenderTexture.WrapBorrowed(0x0000_0001_FFFF_FFFFUL).Width
                )
                .Error
        );
        Assert.Equal(
            RuntimeMeshError.InvalidHandle,
            Assert
                .Throws<RuntimeMeshException>(() => _ = RuntimeMesh.WrapBorrowed(0x0000_0001_FFFF_FFFFUL).VertexCount)
                .Error
        );

        Node node = World.CreateNode(NodeDimension.D3);
        LineRenderer line = harness.AddComponent<LineRenderer>(node);
        line.SetPositions([Vector3.Zero, Vector3.UnitX]);
        Assert.Equal(
            LineRendererError.PointOutOfBounds,
            Assert.Throws<LineRendererException>(() => line.GetPosition(2)).Error
        );
        Assert.Equal(Vector3.UnitX, line.GetPosition(1));

        // A node with no renderer that draws a material has nothing to override.
        Assert.Equal(
            MaterialOverrideError.MissingRenderer,
            Assert.Throws<MaterialOverrideException>(() => new MaterialOverrides(node.Inner).ClearAll()).Error
        );
    }
}
