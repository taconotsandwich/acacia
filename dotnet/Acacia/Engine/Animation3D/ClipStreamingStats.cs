#nullable enable
namespace Acacia.Engine.Animation3D;

/// <summary>
/// Segment residency counters. ReferencedSerializedBytes measures serialized payloads, not decoded heap or GPU memory.
/// </summary>
internal readonly record struct ClipStreamingStats(
    uint ReferencedSegments,
    ulong ReferencedSerializedBytes,
    uint PrefetchSegments,
    uint RefusedPrefetches,
    uint LoadingSegments,
    ulong EvictedSegments
);
