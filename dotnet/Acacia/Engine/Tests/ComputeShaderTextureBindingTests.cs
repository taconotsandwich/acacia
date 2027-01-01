using Acacia.Engine.Compute;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ComputeShaderTextureBindingTests
{
    private static readonly AssetId TextureAssetId = AssetId.FromUuid(new Guid("52b1c2d3-4e5f-4a6b-8c7d-9e0f1a2b3c4d"));

    [Fact]
    public void SetTexture_And_SetStorageTexture_ValidateManagedArgumentsBeforeNativeCall()
    {
        var shader = ComputeShader.WrapBorrowed(123);
        var input = new ComputeInput(123, 0);
        var renderTexture = RuntimeRenderTexture.WrapBorrowed(456);

        Assert.Throws<ArgumentNullException>(() => shader.SetStorageTexture(input, null!));

        renderTexture.Dispose();
        Assert.Throws<ObjectDisposedException>(() => shader.SetStorageTexture(input, renderTexture));

        shader.Dispose();
        Assert.Throws<ObjectDisposedException>(() => shader.SetTexture(input, TextureRef.Empty));
        Assert.Throws<ObjectDisposedException>(() =>
            shader.SetStorageTexture(input, RuntimeRenderTexture.WrapBorrowed(1))
        );
    }

    [Fact]
    public void SetTexture_And_SetStorageTexture_EnforceBindingRulesAndKeepPreviousBindings()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "compute-texture-bindings",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_test_world_drain_dropped_handles",
                "acacia_test_compute_shader_install",
                "acacia_test_compute_render_texture_create",
                "acacia_compute_shader_kernel",
                "acacia_compute_shader_input",
                "acacia_compute_shader_last_error",
                "acacia_compute_shader_set_texture",
                "acacia_compute_shader_set_storage_texture",
                "acacia_compute_shader_dispatch",
                "acacia_compute_shader_destroy",
                "acacia_runtime_texture_create",
                "acacia_runtime_texture_destroy",
                "acacia_runtime_render_texture_create",
                "acacia_runtime_render_texture_destroy",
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

            ComputeKernel main = shader.Kernel("main");
            ComputeInput source = shader.Input("source");
            ComputeInput target = shader.Input("target");
            Assert.Contains("'missing'", Refuses(ComputeShaderError.KernelNotFound, () => shader.Kernel("missing")));
            Assert.Contains("'missing'", Refuses(ComputeShaderError.InputNotFound, () => shader.Input("missing")));

            // Handles of no shader, as a default one is, and of another shader are refused.
            Refuses(ComputeShaderError.ForeignKernel, () => shader.Dispatch(default, 1, 1, 1));
            Refuses(ComputeShaderError.ForeignInput, () => shader.SetInt(default, 1));
            Refuses(ComputeShaderError.ForeignInput, () => shader.SetInt(new ComputeInput(1, source.Slot), 1));

            // Dispatching before the inputs are set is refused at queue time.
            Assert.Contains("'source'", Refuses(ComputeShaderError.InputNotSet, () => shader.Dispatch(main, 1, 1, 1)));

            using var runtimeTex = new RuntimeTexture(4, 4, TextureFormat.Rgba8Unorm);
            using var rgba16Rt = new RuntimeRenderTexture(4, 4, TextureFormat.Rgba16Float);
            using var rgba32Rt = new RuntimeRenderTexture(4, 4, TextureFormat.Rgba32Float);
            ulong msaaHandle = NativeTestFixtures.acacia_test_compute_render_texture_create(
                (byte)TextureFormat.Rgba16Float,
                4
            );
            Assert.NotEqual(0UL, msaaHandle);
            var msaaRt = RuntimeRenderTexture.WrapBorrowed(msaaHandle);

            // SetTexture accepts every TextureRef kind, including implicit conversions from RuntimeTexture.
            shader.SetTexture(source, runtimeTex);
            shader.SetTexture(source, rgba32Rt);
            shader.SetTexture(source, AssetRef<TextureAsset>.From(TextureAssetId));
            shader.SetTexture(source, AssetRef<RenderTextureAsset>.From(TextureAssetId));
            shader.SetTexture(source, runtimeTex);

            Assert.Contains("'target'", Refuses(ComputeShaderError.InputNotSet, () => shader.Dispatch(main, 1, 1, 1)));

            shader.SetStorageTexture(target, rgba16Rt);
            shader.Dispatch(main, 1, 1, 1);

            // The workgroup counts of an indirect dispatch come from any buffer.
            var args = new ComputeBuffer(4, sizeof(uint));
            shader.DispatchIndirect(main, args, sizeof(uint));
            Refuses(ComputeShaderError.MisalignedIndirectOffset, () => shader.DispatchIndirect(main, args, 2));
            Refuses(ComputeShaderError.IndirectArgumentsOutOfRange, () => shader.DispatchIndirect(main, args, 8));

            Refuses(ComputeShaderError.InputTypeMismatch, () => shader.SetTexture(target, runtimeTex));
            Refuses(ComputeShaderError.InputTypeMismatch, () => shader.SetFloat(source, 1f));
            Refuses(ComputeShaderError.InputTypeMismatch, () => shader.SetBuffer(source, args));
            Refuses(ComputeShaderError.InputTypeMismatch, () => shader.SetStorageTexture(source, rgba16Rt));
            Refuses(ComputeShaderError.NilTexture, () => shader.SetTexture(source, TextureRef.Empty));

            string wrongFormat = Refuses(ComputeShaderError.StorageFormatMismatch, () =>
                shader.SetStorageTexture(target, rgba32Rt)
            );
            Assert.Contains("Rgba16Float", wrongFormat, StringComparison.Ordinal);
            Assert.Contains("Rgba32Float", wrongFormat, StringComparison.Ordinal);
            Refuses(ComputeShaderError.MultisampledStorageTexture, () => shader.SetStorageTexture(target, msaaRt));
            var deadRt = RuntimeRenderTexture.WrapBorrowed(0x0000_0001_FFFF_FFFFUL);
            Refuses(ComputeShaderError.InvalidRenderTexture, () => shader.SetStorageTexture(target, deadRt));

            // Every refused write kept the prior valid bindings intact.
            shader.Dispatch(main, 1, 1, 1);

            // Destroying the shader and the buffer releases them at frame end, and then calls refuse the dead handles.
            var borrowedArgs = ComputeBuffer.WrapBorrowed(args.Handle, args.Count, args.Stride);
            args.Dispose();
            Assert.Equal(StatusCode.Ok, NativeTestFixtures.acacia_test_world_drain_dropped_handles());
            Refuses(ComputeShaderError.InvalidIndirectBuffer, () => shader.DispatchIndirect(main, borrowedArgs));
            Assert.Equal(
                ComputeBufferError.InvalidBufferHandle,
                Assert.Throws<ComputeBufferException>(() => borrowedArgs.SetData<uint>(new uint[4])).Error
            );
            Assert.Equal(
                ReadbackError.SourceDestroyed,
                Assert.Throws<ReadbackException>(() => borrowedArgs.GetData<uint>(new uint[4])).Error
            );
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_compute_shader_destroy(shaderHandle));
            Assert.Equal(StatusCode.Ok, NativeTestFixtures.acacia_test_world_drain_dropped_handles());
            Refuses(ComputeShaderError.InvalidShaderHandle, () => shader.Kernel("main"));
            Refuses(ComputeShaderError.InvalidShaderHandle, () => shader.SetTexture(source, runtimeTex));
            Refuses(ComputeShaderError.InvalidShaderHandle, () => shader.SetStorageTexture(target, rgba16Rt));
            Refuses(ComputeShaderError.InvalidShaderHandle, () => shader.Dispatch(main, 1, 1, 1));
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void AsyncGpuReadback_SurvivesImmediateDisposeOfComputeBufferAndRenderTexture(bool unrendered)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "compute-readback-dispose",
                "acacia_test_compute_readback_world_install",
                "acacia_test_compute_readback_world_uninstall",
                "acacia_test_compute_readback_step",
                "acacia_test_compute_readback_fill_texture",
                "acacia_compute_buffer_create",
                "acacia_compute_buffer_set_data",
                "acacia_compute_buffer_get_count",
                "acacia_compute_buffer_destroy",
                "acacia_runtime_render_texture_create",
                "acacia_runtime_render_texture_get_width",
                "acacia_runtime_render_texture_destroy",
                "acacia_readback_request_buffer",
                "acacia_readback_request_texture",
                "acacia_readback_poll",
                "acacia_readback_get_data",
                "acacia_readback_release",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong world = NativeTestFixtures.acacia_test_compute_readback_world_install();
        Assert.NotEqual(0UL, world);
        try
        {
            byte[] expectedBuffer = [11, 22, 33, 44, 55];
            var buffer = new ComputeBuffer(expectedBuffer.Length, 1);
            ulong rawBufferHandle = buffer.Handle;
            buffer.SetData<byte>(expectedBuffer);
            using var bufferReadback = AsyncGpuReadback.Request(buffer);
            buffer.Dispose();

            byte[] expectedPixels = [10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255];
            var renderTexture = new RuntimeRenderTexture(2, 2, TextureFormat.Rgba8UnormSrgb);
            ulong rawTextureHandle = renderTexture.Handle;
            unsafe
            {
                fixed (byte* ptr = expectedPixels)
                {
                    Assert.Equal(
                        StatusCode.Ok,
                        NativeTestFixtures.acacia_test_compute_readback_fill_texture(
                            rawTextureHandle,
                            (nint)ptr,
                            expectedPixels.Length
                        )
                    );
                }
            }
            using var textureReadback = AsyncGpuReadback.Request(renderTexture);
            Assert.Equal(
                ReadbackError.NotReady,
                Assert.Throws<ReadbackException>(() => textureReadback.GetData<byte>(new byte[16])).Error
            );
            renderTexture.Dispose();

            byte stepFlag = unrendered ? (byte)1 : (byte)0;
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_compute_readback_step(world, stepFlag));

            WaitUntilFinished(bufferReadback);
            WaitUntilFinished(textureReadback);

            Assert.Null(bufferReadback.Error);
            Assert.True(bufferReadback.Done);
            byte[] actualBuffer = new byte[expectedBuffer.Length];
            Assert.Equal(expectedBuffer.Length, bufferReadback.GetData<byte>(actualBuffer));
            Assert.Equal(expectedBuffer, actualBuffer);

            Assert.Null(textureReadback.Error);
            Assert.True(textureReadback.Done);
            byte[] actualPixels = new byte[expectedPixels.Length];
            Assert.Equal(expectedPixels.Length, textureReadback.GetData<byte>(actualPixels));
            Assert.Equal(expectedPixels, actualPixels);
            List<int> pixels = [1, 2, 3, 4, 5];
            Assert.Equal(4, textureReadback.GetData(pixels));
            Assert.Equal(4, pixels.Count);

            unsafe
            {
                int count;
                Assert.Equal(
                    StatusCode.InvalidArgument,
                    NativeMethods.acacia_compute_buffer_get_count(rawBufferHandle, (nint)(&count))
                );
                uint width;
                Assert.Equal(
                    StatusCode.InvalidArgument,
                    NativeMethods.acacia_runtime_render_texture_get_width(rawTextureHandle, (nint)(&width))
                );
            }
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_compute_readback_world_uninstall(world));
        }
    }

    /// <summary>Checks that <paramref name="call"/> fails for that reason, and gives its message.</summary>
    private static string Refuses(ComputeShaderError error, Action call)
    {
        var failure = Assert.Throws<ComputeShaderException>(call);
        Assert.Equal(error, failure.Error);
        return failure.Message;
    }

    private static void WaitUntilFinished(GpuReadbackRequest request)
    {
        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(10);
        while (!request.Done && request.Error is null && DateTime.UtcNow < deadline)
            Thread.Sleep(1);
    }
}
