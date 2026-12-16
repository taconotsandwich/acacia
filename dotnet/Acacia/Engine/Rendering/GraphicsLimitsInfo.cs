#nullable enable

namespace Acacia.Engine.Rendering;

internal sealed record GraphicsLimitsInfo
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
