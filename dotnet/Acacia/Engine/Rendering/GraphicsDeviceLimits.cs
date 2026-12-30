#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Curated GPU resource and compute dispatch limits reported by the active graphics device.
/// </summary>
public readonly record struct GraphicsDeviceLimits
{
    public uint MaxTextureDimension1D { get; init; }
    public uint MaxTextureDimension2D { get; init; }
    public uint MaxTextureDimension3D { get; init; }
    public uint MaxTextureArrayLayers { get; init; }
    public uint MaxBindGroups { get; init; }
    public uint MaxBindingsPerBindGroup { get; init; }
    public uint MaxSampledTexturesPerShaderStage { get; init; }
    public uint MaxSamplersPerShaderStage { get; init; }
    public uint MaxStorageBuffersPerShaderStage { get; init; }
    public uint MaxStorageTexturesPerShaderStage { get; init; }
    public uint MaxUniformBuffersPerShaderStage { get; init; }
    public ulong MaxUniformBufferBindingSize { get; init; }
    public ulong MaxStorageBufferBindingSize { get; init; }
    public uint MinUniformBufferOffsetAlignment { get; init; }
    public uint MinStorageBufferOffsetAlignment { get; init; }
    public ulong MaxBufferSize { get; init; }
    public uint MaxVertexBuffers { get; init; }
    public uint MaxVertexAttributes { get; init; }
    public uint MaxVertexBufferArrayStride { get; init; }
    public uint MaxColorAttachments { get; init; }
    public uint MaxComputeWorkgroupStorageSize { get; init; }
    public uint MaxComputeWorkgroupSizeX { get; init; }
    public uint MaxComputeWorkgroupSizeY { get; init; }
    public uint MaxComputeWorkgroupSizeZ { get; init; }
    public uint MaxComputeInvocationsPerWorkgroup { get; init; }
    public uint MaxComputeWorkgroupsPerDimension { get; init; }

    internal static GraphicsDeviceLimits FromFfi(FfiGraphicsDeviceLimits raw) =>
        new()
        {
            MaxTextureDimension1D = raw.MaxTextureDimension1d,
            MaxTextureDimension2D = raw.MaxTextureDimension2d,
            MaxTextureDimension3D = raw.MaxTextureDimension3d,
            MaxTextureArrayLayers = raw.MaxTextureArrayLayers,
            MaxBindGroups = raw.MaxBindGroups,
            MaxBindingsPerBindGroup = raw.MaxBindingsPerBindGroup,
            MaxSampledTexturesPerShaderStage = raw.MaxSampledTexturesPerShaderStage,
            MaxSamplersPerShaderStage = raw.MaxSamplersPerShaderStage,
            MaxStorageBuffersPerShaderStage = raw.MaxStorageBuffersPerShaderStage,
            MaxStorageTexturesPerShaderStage = raw.MaxStorageTexturesPerShaderStage,
            MaxUniformBuffersPerShaderStage = raw.MaxUniformBuffersPerShaderStage,
            MaxUniformBufferBindingSize = raw.MaxUniformBufferBindingSize,
            MaxStorageBufferBindingSize = raw.MaxStorageBufferBindingSize,
            MinUniformBufferOffsetAlignment = raw.MinUniformBufferOffsetAlignment,
            MinStorageBufferOffsetAlignment = raw.MinStorageBufferOffsetAlignment,
            MaxBufferSize = raw.MaxBufferSize,
            MaxVertexBuffers = raw.MaxVertexBuffers,
            MaxVertexAttributes = raw.MaxVertexAttributes,
            MaxVertexBufferArrayStride = raw.MaxVertexBufferArrayStride,
            MaxColorAttachments = raw.MaxColorAttachments,
            MaxComputeWorkgroupStorageSize = raw.MaxComputeWorkgroupStorageSize,
            MaxComputeWorkgroupSizeX = raw.MaxComputeWorkgroupSizeX,
            MaxComputeWorkgroupSizeY = raw.MaxComputeWorkgroupSizeY,
            MaxComputeWorkgroupSizeZ = raw.MaxComputeWorkgroupSizeZ,
            MaxComputeInvocationsPerWorkgroup = raw.MaxComputeInvocationsPerWorkgroup,
            MaxComputeWorkgroupsPerDimension = raw.MaxComputeWorkgroupsPerDimension,
        };
}
