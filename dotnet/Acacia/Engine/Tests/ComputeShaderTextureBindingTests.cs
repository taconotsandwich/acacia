using Acacia.Engine.Compute;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ComputeShaderTextureBindingTests
{
    private static readonly AssetId TextureAssetId = AssetId.FromUuid(
        new Guid("52b1c2d3-4e5f-4a6b-8c7d-9e0f1a2b3c4d")
    );

    [Fact]
    public void SetTexture_And_SetStorageTexture_ValidateManagedArgumentsBeforeNativeCall()
    {
        var shader = ComputeShader.WrapBorrowed(123);
        var renderTexture = RenderTexture.WrapBorrowed(456);

        Assert.Throws<ArgumentException>(() => shader.SetTexture("", TextureRef.Empty));
        Assert.Throws<ArgumentException>(() => shader.SetTexture(" ", TextureRef.Empty));
        Assert.Throws<ArgumentException>(() => shader.SetStorageTexture("", renderTexture));
        Assert.Throws<ArgumentException>(() => shader.SetStorageTexture(" ", renderTexture));
        Assert.Throws<ArgumentNullException>(() => shader.SetStorageTexture("target", null!));

        renderTexture.Dispose();
        Assert.Throws<ObjectDisposedException>(() => shader.SetStorageTexture("target", renderTexture));

        shader.Dispose();
        Assert.Throws<ObjectDisposedException>(() => shader.SetTexture("source", TextureRef.Empty));
        Assert.Throws<ObjectDisposedException>(() => shader.SetStorageTexture("target", RenderTexture.WrapBorrowed(1)));
    }

    [Fact]
    public void SetTexture_And_SetStorageTexture_EnforceBindingRulesAndKeepPreviousBindings()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "compute-texture-bindings",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_test_compute_shader_install",
                "acacia_test_compute_render_texture_create",
                "acacia_compute_shader_set_texture",
                "acacia_compute_shader_set_storage_texture",
                "acacia_compute_shader_dispatch",
                "acacia_compute_shader_destroy",
                "acacia_runtime_texture_create",
                "acacia_runtime_texture_destroy",
                "acacia_render_texture_create",
                "acacia_render_texture_destroy",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0UL, world);
        try
        {
            ulong shaderHandle = NativeTestFixtures.acacia_test_compute_shader_install();
            Assert.NotEqual(0UL, shaderHandle);
            var shader = ComputeShader.WrapBorrowed(shaderHandle);

            // Rule 3: dispatching before bindings are set is refused at queue time.
            var missingSource = Assert.Throws<InvalidOperationException>(() => shader.Dispatch(0, 1, 1, 1));
            Assert.Contains("missing texture binding 'source'", missingSource.Message, StringComparison.Ordinal);

            using var runtimeTex = new RuntimeTexture(4, 4, TextureFormat.Rgba8Unorm);
            using var rgba16Rt = new RenderTexture(4, 4, TextureFormat.Rgba16Float);
            using var rgba32Rt = new RenderTexture(4, 4, TextureFormat.Rgba32Float);
            ulong msaaHandle = NativeTestFixtures.acacia_test_compute_render_texture_create(
                (byte)TextureFormat.Rgba16Float,
                4
            );
            Assert.NotEqual(0UL, msaaHandle);
            var msaaRt = RenderTexture.WrapBorrowed(msaaHandle);

            // SetTexture accepts every TextureRef kind, including implicit conversions from RuntimeTexture.
            shader.SetTexture("source", runtimeTex);
            shader.SetTexture("source", rgba32Rt);
            shader.SetTexture("source", AssetRef<TextureAsset>.From(TextureAssetId));
            shader.SetTexture("source", AssetRef<RenderTextureAsset>.From(TextureAssetId));
            shader.SetTexture("source", runtimeTex);

            // Rule 3: storage texture is still missing.
            var missingTarget = Assert.Throws<InvalidOperationException>(() => shader.Dispatch(0, 1, 1, 1));
            Assert.Contains(
                "missing storage texture binding 'target'",
                missingTarget.Message,
                StringComparison.Ordinal
            );

            // Valid storage texture binding allows Dispatch.
            shader.SetStorageTexture("target", rgba16Rt);
            shader.Dispatch(0, 1, 1, 1);

            // Rule 2 refusals on SetTexture: storage name and nil TextureRef.
            var notTexture = Assert.Throws<InvalidOperationException>(() => shader.SetTexture("target", runtimeTex));
            Assert.Contains("no sampled texture binding 'target'", notTexture.Message, StringComparison.Ordinal);

            var nilTexture = Assert.Throws<InvalidOperationException>(() =>
                shader.SetTexture("source", TextureRef.Empty)
            );
            Assert.Contains("cannot be nil", nilTexture.Message, StringComparison.Ordinal);

            // Rule 2 refusals on SetStorageTexture: sampled name, format mismatch, multisampled, dead handle.
            var notStorage = Assert.Throws<InvalidOperationException>(() =>
                shader.SetStorageTexture("source", rgba16Rt)
            );
            Assert.Contains("no storage texture binding 'source'", notStorage.Message, StringComparison.Ordinal);

            var wrongFormat = Assert.Throws<InvalidOperationException>(() =>
                shader.SetStorageTexture("target", rgba32Rt)
            );
            Assert.Contains("Rgba16Float", wrongFormat.Message, StringComparison.Ordinal);
            Assert.Contains("Rgba32Float", wrongFormat.Message, StringComparison.Ordinal);

            var multisampled = Assert.Throws<InvalidOperationException>(() =>
                shader.SetStorageTexture("target", msaaRt)
            );
            Assert.Contains("single-sample", multisampled.Message, StringComparison.Ordinal);

            var deadRt = RenderTexture.WrapBorrowed(0x0000_0001_FFFF_FFFFUL);
            var invalidRt = Assert.Throws<InvalidOperationException>(() => shader.SetStorageTexture("target", deadRt));
            Assert.Contains("invalid render texture handle", invalidRt.Message, StringComparison.Ordinal);

            // Every refused write kept the prior valid bindings intact.
            shader.Dispatch(0, 1, 1, 1);

            // Destroying the shader makes both setters refuse the dead shader handle.
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_compute_shader_destroy(shaderHandle));
            var deadShaderTex = Assert.Throws<InvalidOperationException>(() => shader.SetTexture("source", runtimeTex));
            Assert.Contains("invalid compute shader handle", deadShaderTex.Message, StringComparison.Ordinal);

            var deadShaderStorage = Assert.Throws<InvalidOperationException>(() =>
                shader.SetStorageTexture("target", rgba16Rt)
            );
            Assert.Contains("invalid compute shader handle", deadShaderStorage.Message, StringComparison.Ordinal);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
