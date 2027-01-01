using System;
using Acacia.Engine.Compute;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The engine reports compute and readback errors as numbers. The Rust tests of
/// acacia-compute-ffi hold the same names in the same order.
/// </summary>
public sealed class ComputeErrorNumberTests
{
    [Fact]
    public void ComputeShaderErrorMembersKeepTheirNumbers() =>
        AssertNumberedInOrder(
            ComputeShaderError.MissingResource,
            ComputeShaderError.ShaderNotLoaded,
            ComputeShaderError.NotComputeShader,
            ComputeShaderError.PackageUnavailable,
            ComputeShaderError.ModuleNotCreated,
            ComputeShaderError.InvalidShaderHandle,
            ComputeShaderError.KernelNotFound,
            ComputeShaderError.ForeignKernel,
            ComputeShaderError.InputNotFound,
            ComputeShaderError.ForeignInput,
            ComputeShaderError.InputTypeMismatch,
            ComputeShaderError.NonFiniteValue,
            ComputeShaderError.InvalidBuffer,
            ComputeShaderError.NilTexture,
            ComputeShaderError.StorageFormatMismatch,
            ComputeShaderError.MultisampledStorageTexture,
            ComputeShaderError.InvalidRenderTexture,
            ComputeShaderError.EmptyGroupCount,
            ComputeShaderError.InputNotSet,
            ComputeShaderError.InvalidIndirectBuffer,
            ComputeShaderError.MisalignedIndirectOffset,
            ComputeShaderError.IndirectArgumentsOutOfRange
        );

    [Fact]
    public void ComputeBufferErrorMembersKeepTheirNumbers() =>
        AssertNumberedInOrder(
            ComputeBufferError.MissingResource,
            ComputeBufferError.InvalidSize,
            ComputeBufferError.InvalidBufferHandle,
            ComputeBufferError.DataLengthMismatch
        );

    [Fact]
    public void ReadbackErrorMembersKeepTheirNumbers() =>
        AssertNumberedInOrder(
            ReadbackError.ReadbackUnavailable,
            ReadbackError.SourceDestroyed,
            ReadbackError.MultisampledTexture,
            ReadbackError.UnsupportedFormat,
            ReadbackError.UnsupportedSize,
            ReadbackError.ScreenNotCopyable,
            ReadbackError.GpuFailure,
            ReadbackError.WorkerUnavailable,
            ReadbackError.NotReady,
            ReadbackError.AlreadyReleased,
            ReadbackError.TextureNotCreated
        );

    private static void AssertNumberedInOrder<T>(params T[] members)
        where T : struct, Enum
    {
        Assert.Equal(Enum.GetValues<T>(), members);
        for (int place = 0; place < members.Length; place++)
        {
            Assert.Equal(place, Convert.ToInt32(members[place]));
        }
    }
}
