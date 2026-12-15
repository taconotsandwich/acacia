#nullable enable
namespace Acacia.Engine.Animation3D;

public readonly record struct ClipStreamingBudget(float LookaheadSeconds, uint MaxPrefetchSegments);
