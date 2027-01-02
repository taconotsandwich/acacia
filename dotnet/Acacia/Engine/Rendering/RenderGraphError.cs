#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Failure categories reported by <see cref="RenderGraph"/> operations.</summary>
public enum RenderGraphError : byte
{
    ResourceNotFound = 0,
    ResourceNotTexture = 1,
    ResourceNotBuffer = 2,
    ResourceNotWritten = 3,
    OrphanWriter = 4,
    CyclicDependency = 5,
    NoOutput = 6,
    DuplicateResource = 7,
    DepthResolveUnavailable = 8,
    GpuFailure = 9,
    InvalidHandle = 10,
    InvalidTargetName = 11,
    InvalidDimensions = 12,
    InvalidMipLevels = 13,
    InvalidScale = 14,
    InvalidSampleCount = 15,
    InvalidSize = 16,
    InvalidColor = 17,
    InvalidDepth = 18,
    InvalidSigma = 19,
    IncompatibleTarget = 20,
    SameSourceAndDestination = 21,
    ForeignKernel = 22,
    ForeignInput = 23,
    InvalidWorkgroups = 24,
    InvalidParameterName = 25,
    InvalidParameterValue = 26,
    InvalidInstanceCount = 27,
    UnsupportedOperation = 28,
}
