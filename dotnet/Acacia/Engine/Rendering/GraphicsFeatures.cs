#nullable enable

namespace Acacia.Engine.Rendering;

[Flags]
internal enum GraphicsFeatures : ulong
{
    None = 0,
    TimestampQuery = 1UL << 0,
    TimestampQueryInsideEncoders = 1UL << 1,
    Multiview = 1UL << 2,
    IndirectFirstInstance = 1UL << 3,
    MultiDrawIndirect = 1UL << 4,
    MultiDrawIndirectCount = 1UL << 5,
    TextureBindingArray = 1UL << 6,
    BufferBindingArray = 1UL << 7,
    StorageResourceBindingArray = 1UL << 8,
    PartiallyBoundBindingArray = 1UL << 9,
    SampledTextureStorageBufferNonUniformIndex = 1UL << 10,
    UniformBufferStorageTextureNonUniformIndex = 1UL << 11,
    DepthClipControl = 1UL << 12,
    ImmediateData = 1UL << 13,
    TextureCompressionBc = 1UL << 14,
    TextureCompressionEtc2 = 1UL << 15,
    TextureCompressionAstc = 1UL << 16,
    ShaderF16 = 1UL << 17,
    Float32Filterable = 1UL << 18,
    TextureFormat16BitNorm = 1UL << 19,
    CubeArrayTextures = 1UL << 20,
    ComparisonSamplers = 1UL << 21,
    TextureAdapterSpecificFormatFeatures = 1UL << 22,
    AddressModeClampToZero = 1UL << 23,
    AddressModeClampToBorder = 1UL << 24,
    DualSourceBlending = 1UL << 25,
}
