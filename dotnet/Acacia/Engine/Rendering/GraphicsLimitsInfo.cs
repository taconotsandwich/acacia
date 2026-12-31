#nullable enable

namespace Acacia.Engine.Rendering;

internal sealed record GraphicsLimitsInfo
{
    public GraphicsDeviceLimits Device { get; init; }
    public uint MaxTextureDimension1D => Device.MaxTextureDimension1D;
    public uint MaxTextureDimension2D => Device.MaxTextureDimension2D;
    public uint MaxTextureDimension3D => Device.MaxTextureDimension3D;
    public uint MaxTextureArrayLayers => Device.MaxTextureArrayLayers;
    public uint MaxBindGroups => Device.MaxBindGroups;
    public uint MaxBindingsPerBindGroup => Device.MaxBindingsPerBindGroup;
    public uint MaxBindingArraySampledImageElementsPerShaderStage { get; init; }
    public uint MaxBindingArrayStorageImageElementsPerShaderStage { get; init; }
    public uint MaxBindingArrayUniformBufferElementsPerShaderStage { get; init; }
    public uint MaxBindingArrayStorageBufferElementsPerShaderStage { get; init; }
    public uint MaxBindingArraySamplerElementsPerShaderStage { get; init; }
    public uint MaxSampledTexturesPerShaderStage => Device.MaxSampledTexturesPerShaderStage;
    public uint MaxSamplersPerShaderStage => Device.MaxSamplersPerShaderStage;
    public uint MaxStorageBuffersPerShaderStage => Device.MaxStorageBuffersPerShaderStage;
    public uint MaxStorageTexturesPerShaderStage => Device.MaxStorageTexturesPerShaderStage;
    public uint MaxUniformBuffersPerShaderStage => Device.MaxUniformBuffersPerShaderStage;
    public uint MaxDynamicUniformBuffersPerPipelineLayout { get; init; }
    public uint MaxDynamicStorageBuffersPerPipelineLayout { get; init; }
    public ulong MaxUniformBufferBindingSize => Device.MaxUniformBufferBindingSize;
    public ulong MaxStorageBufferBindingSize => Device.MaxStorageBufferBindingSize;
    public uint MinUniformBufferOffsetAlignment => Device.MinUniformBufferOffsetAlignment;
    public uint MinStorageBufferOffsetAlignment => Device.MinStorageBufferOffsetAlignment;
    public ulong MaxBufferSize => Device.MaxBufferSize;
    public uint MaxVertexBuffers => Device.MaxVertexBuffers;
    public uint MaxVertexAttributes => Device.MaxVertexAttributes;
    public uint MaxVertexBufferArrayStride => Device.MaxVertexBufferArrayStride;
    public uint MaxInterStageShaderComponents { get; init; }
    public uint MaxInterStageShaderVariables { get; init; }
    public uint MaxColorAttachments => Device.MaxColorAttachments;
    public uint MaxColorAttachmentBytesPerSample { get; init; }
    public uint MaxComputeWorkgroupStorageSize => Device.MaxComputeWorkgroupStorageSize;
    public uint[] MaxComputeWorkgroupSize =>
        [Device.MaxComputeWorkgroupSizeX, Device.MaxComputeWorkgroupSizeY, Device.MaxComputeWorkgroupSizeZ];
    public uint MaxComputeInvocationsPerWorkgroup => Device.MaxComputeInvocationsPerWorkgroup;
    public uint MaxComputeWorkgroupsPerDimension => Device.MaxComputeWorkgroupsPerDimension;
    public uint MaxImmediateDataSize { get; init; }
    public uint MaxNonSamplerBindings { get; init; }
    public uint MaxMultiviewViewCount { get; init; }
}
