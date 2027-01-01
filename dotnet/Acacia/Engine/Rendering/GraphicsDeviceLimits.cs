#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Curated GPU resource and compute dispatch limits reported by the active graphics device.
/// </summary>
public readonly record struct GraphicsDeviceLimits
{
    public int MaxTextureDimension1D { get; init; }
    public int MaxTextureDimension2D { get; init; }
    public int MaxTextureDimension3D { get; init; }
    public int MaxTextureArrayLayers { get; init; }

    /// <summary>The size in bytes of the largest buffer a shader can use.</summary>
    public long MaxBufferSize { get; init; }
    public int MaxColorAttachments { get; init; }
    public int MaxComputeWorkgroupStorageSize { get; init; }
    public int MaxComputeWorkgroupSizeX { get; init; }
    public int MaxComputeWorkgroupSizeY { get; init; }
    public int MaxComputeWorkgroupSizeZ { get; init; }
    public int MaxComputeInvocationsPerWorkgroup { get; init; }
    public int MaxComputeWorkgroupsPerDimension { get; init; }

    internal static GraphicsDeviceLimits FromFfi(FfiGraphicsDeviceLimits raw) =>
        new()
        {
            MaxTextureDimension1D = Count(raw.MaxTextureDimension1d),
            MaxTextureDimension2D = Count(raw.MaxTextureDimension2d),
            MaxTextureDimension3D = Count(raw.MaxTextureDimension3d),
            MaxTextureArrayLayers = Count(raw.MaxTextureArrayLayers),
            MaxBufferSize = (long)Math.Min(raw.MaxBufferSize, long.MaxValue),
            MaxColorAttachments = Count(raw.MaxColorAttachments),
            MaxComputeWorkgroupStorageSize = Count(raw.MaxComputeWorkgroupStorageSize),
            MaxComputeWorkgroupSizeX = Count(raw.MaxComputeWorkgroupSizeX),
            MaxComputeWorkgroupSizeY = Count(raw.MaxComputeWorkgroupSizeY),
            MaxComputeWorkgroupSizeZ = Count(raw.MaxComputeWorkgroupSizeZ),
            MaxComputeInvocationsPerWorkgroup = Count(raw.MaxComputeInvocationsPerWorkgroup),
            MaxComputeWorkgroupsPerDimension = Count(raw.MaxComputeWorkgroupsPerDimension),
        };

    private static int Count(uint limit) => (int)Math.Min(limit, int.MaxValue);
}
