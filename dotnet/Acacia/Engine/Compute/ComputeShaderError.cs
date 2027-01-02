#nullable enable

namespace Acacia.Engine.Compute;

/// <summary>Why a <see cref="ComputeShader"/> call failed.</summary>
public enum ComputeShaderError : byte
{
    /// <summary>The world lacks something compute shaders need, as it does without a GPU.</summary>
    MissingResource = 0,

    /// <summary>The shader asset is not loaded.</summary>
    ShaderNotLoaded = 1,

    /// <summary>The shader asset has no compute entry point.</summary>
    NotComputeShader = 2,

    /// <summary>The shader library has no compiled package for the asset, or one that cannot be used.</summary>
    PackageUnavailable = 3,

    /// <summary>The GPU device refused the shader module.</summary>
    ModuleNotCreated = 4,

    /// <summary>The compute shader is gone.</summary>
    InvalidShaderHandle = 5,

    /// <summary>The shader has no kernel of that name.</summary>
    KernelNotFound = 6,

    /// <summary>The kernel belongs to another compute shader.</summary>
    ForeignKernel = 7,

    /// <summary>No kernel of the shader uses an input of that name.</summary>
    InputNotFound = 8,

    /// <summary>The input belongs to another compute shader.</summary>
    ForeignInput = 9,

    /// <summary>The input takes another type of value.</summary>
    InputTypeMismatch = 10,

    /// <summary>The value is not finite.</summary>
    NonFiniteValue = 11,

    /// <summary>The compute buffer for the input is gone.</summary>
    InvalidBuffer = 12,

    /// <summary>The texture for the input is nil.</summary>
    NilTexture = 13,

    /// <summary>The render texture has another format than the storage texture input declares.</summary>
    StorageFormatMismatch = 14,

    /// <summary>The render texture for the storage texture input is multisampled.</summary>
    MultisampledStorageTexture = 15,

    /// <summary>The render texture for the input is gone.</summary>
    InvalidRenderTexture = 16,

    /// <summary>A workgroup count of the dispatch is not positive.</summary>
    EmptyGroupCount = 17,

    /// <summary>The kernel uses an input that nothing has set.</summary>
    InputNotSet = 18,

    /// <summary>The buffer with the workgroup counts is gone.</summary>
    InvalidIndirectBuffer = 19,

    /// <summary>The offset of the workgroup counts is not a multiple of 4.</summary>
    MisalignedIndirectOffset = 20,

    /// <summary>Three workgroup counts at the offset pass the end of the buffer.</summary>
    IndirectArgumentsOutOfRange = 21,
}
