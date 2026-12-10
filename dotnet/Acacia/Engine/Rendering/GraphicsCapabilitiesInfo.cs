#nullable enable

namespace Acacia.Engine.Rendering;

[Flags]
public enum GraphicsFeatures : ulong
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

[Flags]
public enum GraphicsTextureUsages : uint
{
    None = 0,
    CopySource = 1U << 0,
    CopyDestination = 1U << 1,
    TextureBinding = 1U << 2,
    StorageBinding = 1U << 3,
    RenderAttachment = 1U << 4,
}

[Flags]
public enum GraphicsTextureFormatFeatures : ushort
{
    None = 0,
    Filterable = 1 << 0,
    Blendable = 1 << 1,
    MultisampleX2 = 1 << 2,
    MultisampleX4 = 1 << 3,
    MultisampleX8 = 1 << 4,
    MultisampleX16 = 1 << 5,
    MultisampleResolve = 1 << 6,
    StorageReadOnly = 1 << 7,
    StorageWriteOnly = 1 << 8,
    StorageReadWrite = 1 << 9,
    Compressed = 1 << 10,
    StorageAtomic = 1 << 11,
}

public enum GraphicsTextureFormat : ushort
{
    R8Unorm = 0,
    R8Snorm = 1,
    R8Uint = 2,
    R8Sint = 3,
    R16Uint = 4,
    R16Sint = 5,
    R16Unorm = 6,
    R16Snorm = 7,
    R16Float = 8,
    Rg8Unorm = 9,
    Rg8Snorm = 10,
    Rg8Uint = 11,
    Rg8Sint = 12,
    R32Uint = 13,
    R32Sint = 14,
    R32Float = 15,
    Rg16Uint = 16,
    Rg16Sint = 17,
    Rg16Unorm = 18,
    Rg16Snorm = 19,
    Rg16Float = 20,
    Rgba8Unorm = 21,
    Rgba8UnormSrgb = 22,
    Rgba8Snorm = 23,
    Rgba8Uint = 24,
    Rgba8Sint = 25,
    Bgra8Unorm = 26,
    Bgra8UnormSrgb = 27,
    Rgb10A2Uint = 28,
    Rgb10A2Unorm = 29,
    Rg11B10Ufloat = 30,
    Rg32Uint = 31,
    Rg32Sint = 32,
    Rg32Float = 33,
    Rgba16Uint = 34,
    Rgba16Sint = 35,
    Rgba16Unorm = 36,
    Rgba16Snorm = 37,
    Rgba16Float = 38,
    Rgba32Uint = 39,
    Rgba32Sint = 40,
    Rgba32Float = 41,
    Stencil8 = 42,
    Depth16Unorm = 43,
    Depth24Plus = 44,
    Depth24PlusStencil8 = 45,
    Depth32Float = 46,
    Depth32FloatStencil8 = 47,
    Bc1RgbaUnorm = 48,
    Bc1RgbaUnormSrgb = 49,
    Bc2RgbaUnorm = 50,
    Bc2RgbaUnormSrgb = 51,
    Bc3RgbaUnorm = 52,
    Bc3RgbaUnormSrgb = 53,
    Bc4RUnorm = 54,
    Bc4RSnorm = 55,
    Bc5RgUnorm = 56,
    Bc5RgSnorm = 57,
    Bc6HRgbUfloat = 58,
    Bc6HRgbFloat = 59,
    Bc7RgbaUnorm = 60,
    Bc7RgbaUnormSrgb = 61,
    Etc2Rgb8Unorm = 62,
    Etc2Rgb8UnormSrgb = 63,
    Etc2Rgb8A1Unorm = 64,
    Etc2Rgb8A1UnormSrgb = 65,
    Etc2Rgba8Unorm = 66,
    Etc2Rgba8UnormSrgb = 67,
    EacR11Unorm = 68,
    EacR11Snorm = 69,
    EacRg11Unorm = 70,
    EacRg11Snorm = 71,
    Nv12 = 72,
    Astc4x4Unorm = 0x100,
    Astc4x4UnormSrgb = 0x101,
    Astc4x4Hdr = 0x102,
    Astc5x4Unorm = 0x103,
    Astc5x4UnormSrgb = 0x104,
    Astc5x4Hdr = 0x105,
    Astc5x5Unorm = 0x106,
    Astc5x5UnormSrgb = 0x107,
    Astc5x5Hdr = 0x108,
    Astc6x5Unorm = 0x109,
    Astc6x5UnormSrgb = 0x10A,
    Astc6x5Hdr = 0x10B,
    Astc6x6Unorm = 0x10C,
    Astc6x6UnormSrgb = 0x10D,
    Astc6x6Hdr = 0x10E,
    Astc8x5Unorm = 0x10F,
    Astc8x5UnormSrgb = 0x110,
    Astc8x5Hdr = 0x111,
    Astc8x6Unorm = 0x112,
    Astc8x6UnormSrgb = 0x113,
    Astc8x6Hdr = 0x114,
    Astc8x8Unorm = 0x115,
    Astc8x8UnormSrgb = 0x116,
    Astc8x8Hdr = 0x117,
    Astc10x5Unorm = 0x118,
    Astc10x5UnormSrgb = 0x119,
    Astc10x5Hdr = 0x11A,
    Astc10x6Unorm = 0x11B,
    Astc10x6UnormSrgb = 0x11C,
    Astc10x6Hdr = 0x11D,
    Astc10x8Unorm = 0x11E,
    Astc10x8UnormSrgb = 0x11F,
    Astc10x8Hdr = 0x120,
    Astc10x10Unorm = 0x121,
    Astc10x10UnormSrgb = 0x122,
    Astc10x10Hdr = 0x123,
    Astc12x10Unorm = 0x124,
    Astc12x10UnormSrgb = 0x125,
    Astc12x10Hdr = 0x126,
    Astc12x12Unorm = 0x127,
    Astc12x12UnormSrgb = 0x128,
    Astc12x12Hdr = 0x129,
}

public sealed record GraphicsTextureFormatCapabilities(
    GraphicsTextureFormat Format,
    GraphicsTextureUsages AllowedUsages,
    GraphicsTextureFormatFeatures Features);

public sealed record GraphicsCapabilitiesInfo(
    GraphicsFeatures Features,
    GraphicsLimitsInfo Limits,
    IReadOnlyList<GraphicsTextureFormatCapabilities> Formats,
    GraphicsFact<ulong> TimestampPeriodPicoseconds);

public sealed record GraphicsLimitsInfo
{
    public uint MaxTextureDimension1D { get; init; }
    public uint MaxTextureDimension2D { get; init; }
    public uint MaxTextureDimension3D { get; init; }
    public uint MaxTextureArrayLayers { get; init; }
    public uint MaxBindGroups { get; init; }
    public uint MaxBindingsPerBindGroup { get; init; }
    public uint MaxBindingArraySampledImageElementsPerShaderStage { get; init; }
    public uint MaxBindingArrayStorageImageElementsPerShaderStage { get; init; }
    public uint MaxBindingArrayUniformBufferElementsPerShaderStage { get; init; }
    public uint MaxBindingArrayStorageBufferElementsPerShaderStage { get; init; }
    public uint MaxBindingArraySamplerElementsPerShaderStage { get; init; }
    public uint MaxSampledTexturesPerShaderStage { get; init; }
    public uint MaxSamplersPerShaderStage { get; init; }
    public uint MaxStorageBuffersPerShaderStage { get; init; }
    public uint MaxStorageTexturesPerShaderStage { get; init; }
    public uint MaxUniformBuffersPerShaderStage { get; init; }
    public uint MaxDynamicUniformBuffersPerPipelineLayout { get; init; }
    public uint MaxDynamicStorageBuffersPerPipelineLayout { get; init; }
    public ulong MaxUniformBufferBindingSize { get; init; }
    public ulong MaxStorageBufferBindingSize { get; init; }
    public uint MinUniformBufferOffsetAlignment { get; init; }
    public uint MinStorageBufferOffsetAlignment { get; init; }
    public ulong MaxBufferSize { get; init; }
    public uint MaxVertexBuffers { get; init; }
    public uint MaxVertexAttributes { get; init; }
    public uint MaxVertexBufferArrayStride { get; init; }
    public uint MaxInterStageShaderComponents { get; init; }
    public uint MaxInterStageShaderVariables { get; init; }
    public uint MaxColorAttachments { get; init; }
    public uint MaxColorAttachmentBytesPerSample { get; init; }
    public uint MaxComputeWorkgroupStorageSize { get; init; }
    public uint[] MaxComputeWorkgroupSize { get; init; } = [];
    public uint MaxComputeInvocationsPerWorkgroup { get; init; }
    public uint MaxComputeWorkgroupsPerDimension { get; init; }
    public uint MaxImmediateDataSize { get; init; }
    public uint MaxNonSamplerBindings { get; init; }
    public uint MaxMultiviewViewCount { get; init; }
}
